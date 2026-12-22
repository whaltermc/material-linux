//! Registry of interactive PTY sessions started from the Android app.
//!
//! A session is one guest shell on a pseudo-terminal. The app reads output by
//! polling `read` with a short timeout and writes keystrokes through `write`.
//! Output and input travel as Base64 inside JSON so arbitrary bytes (partial
//! UTF-8 sequences, control characters) survive the trip.

use crate::base64;
use runtime_core::Result;
use runtime_process::{PtyRead, PtySession};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub struct SessionEntry {
    pub id: u64,
    pub instance: String,
    pub session: Arc<Mutex<PtySession>>,
}

fn sessions() -> &'static Mutex<HashMap<u64, SessionEntry>> {
    static SESSIONS: OnceLock<Mutex<HashMap<u64, SessionEntry>>> = OnceLock::new();
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn insert(instance: &str, session: PtySession) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let entry = SessionEntry {
        id,
        instance: instance.to_string(),
        session: Arc::new(Mutex::new(session)),
    };
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, entry);
    id
}

fn get_session(id: u64) -> Option<Arc<Mutex<PtySession>>> {
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(&id)
        .map(|entry| Arc::clone(&entry.session))
}

fn remove_session(id: u64) -> Option<SessionEntry> {
    sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&id)
}

#[derive(Serialize)]
pub struct StartResponse {
    pub session_id: u64,
    pub pid: u32,
}

#[derive(Serialize)]
pub struct ReadResponse {
    /// Base64 encoded terminal output. Empty when `eof` or on timeout.
    pub data: String,
    pub eof: bool,
    pub exit_code: Option<i32>,
    pub running: bool,
}

pub fn start(instance: &str, session: PtySession) -> StartResponse {
    let pid = session.pid();
    let id = insert(instance, session);
    StartResponse { session_id: id, pid }
}

pub fn read(id: u64, timeout: Duration) -> Result<Option<ReadResponse>> {
    let Some(session) = get_session(id) else {
        return Ok(None);
    };
    let mut guard = session.lock().unwrap_or_else(|e| e.into_inner());
    let response = match guard.read(timeout)? {
        PtyRead::Data(bytes) => ReadResponse {
            data: base64::encode(&bytes),
            eof: false,
            exit_code: None,
            running: true,
        },
        PtyRead::Timeout => {
            let exit = guard.exit_code();
            ReadResponse {
                data: String::new(),
                eof: false,
                exit_code: exit,
                running: exit.is_none(),
            }
        }
        PtyRead::Eof => {
            let code = guard.wait().unwrap_or(1);
            ReadResponse {
                data: String::new(),
                eof: true,
                exit_code: Some(code),
                running: false,
            }
        }
    };
    Ok(Some(response))
}

pub fn write(id: u64, data: &[u8]) -> Result<bool> {
    let Some(session) = get_session(id) else {
        return Ok(false);
    };
    session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .write_input(data)?;
    Ok(true)
}

pub fn resize(id: u64, rows: u16, cols: u16) -> Result<bool> {
    let Some(session) = get_session(id) else {
        return Ok(false);
    };
    session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .resize(rows, cols)?;
    Ok(true)
}

pub fn terminate(id: u64) -> bool {
    let Some(session) = get_session(id) else {
        return false;
    };
    session
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .terminate();
    true
}

pub fn close(id: u64) -> Option<i32> {
    let entry = remove_session(id)?;
    let mutex = match Arc::try_unwrap(entry.session) {
        Ok(mutex) => mutex,
        Err(shared) => {
            // A read is still in progress; terminate through the shared handle.
            let mut guard = shared.lock().unwrap_or_else(|e| e.into_inner());
            guard.terminate();
            return guard.wait().ok();
        }
    };
    let session = mutex.into_inner().unwrap_or_else(|e| e.into_inner());
    Some(session.close().unwrap_or(1))
}

pub fn active_ids() -> Vec<u64> {
    let mut ids: Vec<u64> = sessions()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .keys()
        .copied()
        .collect();
    ids.sort_unstable();
    ids
}
