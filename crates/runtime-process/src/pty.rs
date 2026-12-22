//! Pseudo-terminal (PTY) sessions.
//!
//! The runtime gives each interactive guest shell its own PTY, so programs see
//! a real terminal: line editing, job control, `Ctrl-C`, `isatty()`, terminal
//! size queries and colour output all work the way they do in a normal Linux
//! terminal. The PTY is a host kernel object; nothing here is Android
//! specific.

use crate::command::prepared_command;
use crate::LaunchSpec;
use runtime_core::{Error, Result};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// `ptsname(3)` uses a static buffer, so only one thread may open a PTY at a
/// time.
static PTY_NAME_LOCK: Mutex<()> = Mutex::new(());

/// Result of one read attempt on a PTY.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PtyRead {
    /// No output within the timeout. The session is still open.
    Timeout,
    /// Output bytes from the guest terminal.
    Data(Vec<u8>),
    /// The guest closed the terminal (the shell exited).
    Eof,
}

/// One process tree connected to a pseudo-terminal.
///
/// Drop closes the master side and reaps the child; call [`PtySession::close`]
/// to terminate a still running session first.
pub struct PtySession {
    master: File,
    child: Child,
    eof: bool,
    exit_code: Option<i32>,
}

impl PtySession {
    /// Start a launch spec on a new pseudo-terminal of `rows` x `cols`.
    pub fn spawn(spec: &LaunchSpec, rows: u16, cols: u16) -> Result<Self> {
        let cmd = prepared_command(spec)?;
        Self::spawn_command(cmd, rows, cols)
    }

    /// Start a host command on a new pseudo-terminal.
    ///
    /// The command gets the PTY slave as stdin, stdout and stderr and the
    /// slave becomes its controlling terminal (new session), so job control
    /// and signals such as `Ctrl-C` work.
    pub fn spawn_command(mut cmd: Command, rows: u16, cols: u16) -> Result<Self> {
        let (master, slave) = open_pty(rows, cols)?;
        let slave_in = slave.try_clone()?;
        let slave_out = slave.try_clone()?;
        cmd.stdin(Stdio::from(slave_in))
            .stdout(Stdio::from(slave_out))
            .stderr(Stdio::from(slave));
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd
            .spawn()
            .map_err(|e| Error::Process(format!("failed to start process on a terminal: {e}")))?;
        // `cmd` owns the parent's slave fds. Dropping it here closes them, so
        // the master reports EOF when the guest exits.
        drop(cmd);
        Ok(Self {
            master,
            child,
            eof: false,
            exit_code: None,
        })
    }

    /// Process id of the session leader (the PRoot process).
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    pub fn master_fd(&self) -> RawFd {
        self.master.as_raw_fd()
    }

    /// Send bytes to the guest terminal (keyboard input).
    pub fn write_input(&mut self, data: &[u8]) -> Result<()> {
        self.master.write_all(data)?;
        self.master.flush()?;
        Ok(())
    }

    /// Change the terminal window size. The guest receives `SIGWINCH`.
    pub fn resize(&mut self, rows: u16, cols: u16) -> Result<()> {
        let ws = libc::winsize {
            ws_row: rows.max(1),
            ws_col: cols.max(1),
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let rc = unsafe { libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &ws) };
        if rc != 0 {
            return Err(Error::Process(format!(
                "could not resize terminal: {}",
                std::io::Error::last_os_error()
            )));
        }
        Ok(())
    }

    /// Wait at most `timeout` for terminal output.
    pub fn read(&mut self, timeout: Duration) -> Result<PtyRead> {
        if self.eof {
            return Ok(PtyRead::Eof);
        }
        let fd = self.master.as_raw_fd();
        let mut poll_fd = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let ms = timeout.as_millis().min(i32::MAX as u128) as libc::c_int;
        let rc = unsafe { libc::poll(&mut poll_fd, 1, ms) };
        if rc < 0 {
            let err = std::io::Error::last_os_error();
            if err.kind() == std::io::ErrorKind::Interrupted {
                return Ok(PtyRead::Timeout);
            }
            return Err(Error::Process(format!("terminal poll failed: {err}")));
        }
        if rc == 0 {
            return Ok(PtyRead::Timeout);
        }
        let mut buf = [0u8; 8192];
        match self.master.read(&mut buf) {
            Ok(0) => {
                self.eof = true;
                self.refresh_exit_code();
                Ok(PtyRead::Eof)
            }
            Ok(n) => Ok(PtyRead::Data(buf[..n].to_vec())),
            // On Linux the master reports EIO after the last slave closes.
            Err(e)
                if e.raw_os_error() == Some(libc::EIO)
                    || e.kind() == std::io::ErrorKind::BrokenPipe =>
            {
                self.eof = true;
                self.refresh_exit_code();
                Ok(PtyRead::Eof)
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Ok(PtyRead::Timeout),
            Err(e) => Err(Error::Process(format!("terminal read failed: {e}"))),
        }
    }

    /// Send a signal to the session leader process.
    pub fn signal(&mut self, signal: i32) -> bool {
        unsafe { libc::kill(self.child.id() as libc::pid_t, signal) == 0 }
    }

    /// Exit code when the guest process has already ended.
    pub fn exit_code(&mut self) -> Option<i32> {
        self.refresh_exit_code();
        self.exit_code
    }

    /// Wait up to `timeout` for the guest process to exit.
    pub fn wait_timeout(&mut self, timeout: Duration) -> Result<Option<i32>> {
        let deadline = Instant::now() + timeout;
        loop {
            self.refresh_exit_code();
            if let Some(code) = self.exit_code {
                return Ok(Some(code));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Wait for the guest process to exit.
    pub fn wait(&mut self) -> Result<i32> {
        if let Some(code) = self.exit_code {
            return Ok(code);
        }
        let status = self
            .child
            .wait()
            .map_err(|e| Error::Process(format!("waiting for terminal session failed: {e}")))?;
        let code = exit_code_of(status);
        self.exit_code = Some(code);
        self.eof = true;
        Ok(code)
    }

    /// End the session: terminate the process tree, reap it and close the PTY.
    pub fn close(mut self) -> Option<i32> {
        self.terminate();
        let _ = self.wait();
        self.exit_code
    }

    /// Terminate the process tree if it is still running.
    pub fn terminate(&mut self) {
        if self.exit_code.is_some() {
            return;
        }
        let pid = self.child.id() as libc::pid_t;
        // PRoot is started with --kill-on-exit, so signalling it ends the
        // whole guest tree. Signal the foreground process group as well for
        // the chroot backend and plain host commands.
        if let Ok(pgrp) = self.foreground_pgrp() {
            if pgrp > 0 && pgrp != unsafe { libc::getpgrp() } {
                unsafe {
                    libc::kill(-pgrp, libc::SIGTERM);
                }
            }
        }
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
        let deadline = Instant::now() + Duration::from_millis(1500);
        while Instant::now() < deadline {
            self.refresh_exit_code();
            if self.exit_code.is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
    }

    fn foreground_pgrp(&self) -> std::io::Result<libc::pid_t> {
        let pgrp = unsafe { libc::tcgetpgrp(self.master.as_raw_fd()) };
        if pgrp < 0 {
            Err(std::io::Error::last_os_error())
        } else {
            Ok(pgrp)
        }
    }

    fn refresh_exit_code(&mut self) {
        if self.exit_code.is_some() {
            return;
        }
        if let Ok(Some(status)) = self.child.try_wait() {
            self.exit_code = Some(exit_code_of(status));
            self.eof = true;
        }
    }
}

impl Drop for PtySession {
    fn drop(&mut self) {
        if self.exit_code.is_none() {
            let _ = self.child.kill();
            let _ = self.child.try_wait();
        }
    }
}

fn exit_code_of(status: std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    status
        .code()
        .or_else(|| status.signal().map(|s| 128 + s))
        .unwrap_or(1)
}

fn last_os_error(what: &str) -> Error {
    Error::Process(format!("{what} failed: {}", std::io::Error::last_os_error()))
}

/// Open a PTY pair with the requested window size.
fn open_pty(rows: u16, cols: u16) -> Result<(File, File)> {
    // Hold the lock while `ptsname` fills its static buffer and we open it.
    let _guard = PTY_NAME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let master_fd = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY) };
    if master_fd < 0 {
        return Err(last_os_error("posix_openpt"));
    }
    let master = unsafe { File::from_raw_fd(master_fd) };

    if unsafe { libc::grantpt(master_fd) } != 0 {
        return Err(last_os_error("grantpt"));
    }
    if unsafe { libc::unlockpt(master_fd) } != 0 {
        return Err(last_os_error("unlockpt"));
    }
    let name = unsafe { libc::ptsname(master_fd) };
    if name.is_null() {
        return Err(last_os_error("ptsname"));
    }
    let slave_fd = unsafe { libc::open(name, libc::O_RDWR | libc::O_NOCTTY) };
    if slave_fd < 0 {
        return Err(last_os_error("opening the terminal slave"));
    }
    let slave = unsafe { File::from_raw_fd(slave_fd) };

    let ws = libc::winsize {
        ws_row: rows.max(1),
        ws_col: cols.max(1),
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    unsafe {
        libc::ioctl(slave_fd, libc::TIOCSWINSZ, &ws);
    }
    Ok((master, slave))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn collect_until_exit(session: &mut PtySession, limit: Duration) -> (Vec<u8>, i32) {
        let deadline = Instant::now() + limit;
        let mut out = Vec::new();
        loop {
            match session.read(Duration::from_millis(50)).unwrap() {
                PtyRead::Data(bytes) => out.extend_from_slice(&bytes),
                PtyRead::Timeout => {}
                PtyRead::Eof => break,
            }
            if Instant::now() > deadline {
                panic!("session did not exit in time");
            }
        }
        let code = session.wait().unwrap();
        (out, code)
    }

    #[test]
    fn runs_command_on_a_terminal_and_forwards_exit_code() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "test -t 1 && printf tty-ok; exit 7"]);
        let mut session = PtySession::spawn_command(cmd, 24, 80).unwrap();
        let (out, code) = collect_until_exit(&mut session, Duration::from_secs(5));
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("tty-ok"), "output was {text:?}");
        assert_eq!(code, 7);
    }

    #[test]
    fn interactive_input_and_eof_work() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "read line; echo \"got:$line\""]);
        let mut session = PtySession::spawn_command(cmd, 24, 80).unwrap();
        session.write_input(b"hello\r").unwrap();
        let (out, code) = collect_until_exit(&mut session, Duration::from_secs(5));
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("got:hello"), "output was {text:?}");
        assert_eq!(code, 0);
    }

    #[test]
    fn ctrl_c_reaches_the_foreground_process() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "printf ready; sleep 30"]);
        let mut session = PtySession::spawn_command(cmd, 24, 80).unwrap();
        let mut text = String::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !text.contains("ready") && Instant::now() < deadline {
            if let PtyRead::Data(bytes) = session.read(Duration::from_millis(50)).unwrap() {
                text.push_str(&String::from_utf8_lossy(&bytes));
            }
        }
        assert!(text.contains("ready"), "no prompt: {text:?}");
        session.write_input(&[0x03]).unwrap(); // Ctrl-C
        let code = session.wait_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(code, Some(130), "Ctrl-C should end the foreground command");
    }

    #[test]
    fn resize_updates_the_terminal_size() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "stty size; sleep 0.1"]);
        let mut session = PtySession::spawn_command(cmd, 24, 80).unwrap();
        session.resize(40, 120).unwrap();
        let (out, _) = collect_until_exit(&mut session, Duration::from_secs(5));
        let text = String::from_utf8_lossy(&out);
        assert!(text.contains("40 120"), "output was {text:?}");
    }

    #[test]
    fn terminate_ends_a_running_session() {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "sleep 30"]);
        let mut session = PtySession::spawn_command(cmd, 24, 80).unwrap();
        session.terminate();
        let code = session.wait_timeout(Duration::from_secs(3)).unwrap();
        assert!(code.is_some(), "session should have ended");
    }
}
