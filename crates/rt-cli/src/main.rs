//! Command line front end for the Material Linux runtime.
//!
//! The CLI is a host testing tool and a debugging aid. It has no Android
//! dependencies and can install, inspect and run distributions on any Linux
//! host with PRoot available.

use clap::{Parser, Subcommand};
use runtime_core::{Progress, ProgressEvent, RuntimeLayout};
use runtime_distribution::DistributionManager;
use runtime_process::{detect_proot_tool, run_capture, spawn_interactive, BackendKind, ProotTool};
use runtime_session::{build_shell_spec, inspect_desktop_readiness, HostDesktopRequirements, ShellRequest};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Parser)]
#[command(name = "material-linux-rt", version, about = "Material Linux runtime CLI")]
struct Cli {
    /// Data directory. Holds instances, cache, tmp and backups.
    #[arg(long, global = true, env = "MATERIAL_LINUX_DATA_ROOT")]
    data_root: Option<PathBuf>,

    /// Directory that contains the PRoot files (proot + loader, or libproot.so).
    #[arg(long, global = true, env = "MATERIAL_LINUX_TOOL_DIR")]
    tool_dir: Option<PathBuf>,

    /// Path to a proot executable. Overrides --tool-dir.
    #[arg(long, global = true, env = "MATERIAL_LINUX_PROOT")]
    proot: Option<PathBuf>,

    /// Path to a proot loader. Optional; static PRoot builds embed the loader.
    #[arg(long, global = true)]
    loader: Option<PathBuf>,

    /// Directory with PRoot shared libraries (libtalloc.so, libandroid-shmem.so).
    #[arg(long, global = true)]
    lib_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Show runtime, backend and catalog information.
    Info,
    /// List supported distributions.
    Catalog,
    /// Install a distribution from the catalog: install <distro> <name>.
    Install { distro: String, name: String },
    /// Import a local rootfs archive (tar.gz): import <archive> <name>.
    Import {
        archive: PathBuf,
        name: String,
        #[arg(long)]
        sha256: Option<String>,
    },
    /// List installed instances.
    List,
    /// Remove an instance (backups are kept).
    Remove { name: String },
    /// Show storage use.
    Storage,
    /// Create a backup: backup <name> [--out FILE].
    Backup {
        name: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Restore a backup or rootfs archive to a new instance.
    Restore {
        archive: PathBuf,
        name: String,
        #[arg(long)]
        sha256: Option<String>,
    },
    /// Check that an instance looks usable.
    Verify { name: String },
    /// Show desktop software in an instance and whether a desktop can start.
    Readiness {
        name: String,
        /// Report whether a Wayland display bridge exists on the host side.
        #[arg(long)]
        wayland_bridge: bool,
        /// Report whether GPU acceleration was verified on the host side.
        #[arg(long)]
        gpu_verified: bool,
    },
    /// Show the package update command for an instance.
    UpdatePlan { name: String },
    /// Run a command in an instance: run <name> [--capture] -- <command...>.
    Run {
        name: String,
        #[arg(long, default_value = "proot")]
        backend: String,
        #[arg(long, default_value = "/root")]
        cwd: String,
        /// Capture output and print it as JSON instead of using the terminal.
        #[arg(long)]
        capture: bool,
        /// Kill the process after this many milliseconds (capture mode, 0 = no limit).
        #[arg(long, default_value_t = 0)]
        timeout_ms: u64,
        #[arg(last = true, required = true)]
        command: Vec<String>,
    },
    /// Evaluate the graphics render-path policy for a capabilities JSON string.
    GpuPolicy { caps_json: String },
    /// Evaluate the audio plan for a capabilities JSON string.
    AudioPlan { caps_json: String },
}

struct StderrProgress {
    last: Mutex<Instant>,
    last_stage: Mutex<Option<&'static str>>,
}

impl StderrProgress {
    fn new() -> Self {
        Self {
            last: Mutex::new(Instant::now() - Duration::from_secs(5)),
            last_stage: Mutex::new(None),
        }
    }
}

impl Progress for StderrProgress {
    fn report(&self, event: ProgressEvent) {
        let stage_name = format!("{:?}", event.stage);
        let stage_changed = {
            let mut stage = self.last_stage.lock().unwrap();
            let changed = stage.as_deref() != Some(stage_name.as_str());
            if changed {
                *stage = Some(match event.stage {
                    runtime_core::Stage::Resolve => "Resolve",
                    runtime_core::Stage::Download => "Download",
                    runtime_core::Stage::Verify => "Verify",
                    runtime_core::Stage::Extract => "Extract",
                    runtime_core::Stage::Backup => "Backup",
                    runtime_core::Stage::Restore => "Restore",
                    runtime_core::Stage::Remove => "Remove",
                });
            }
            changed
        };
        let mut last = self.last.lock().unwrap();
        if stage_changed || last.elapsed() >= Duration::from_millis(500) {
            *last = Instant::now();
            let mut line = format!("[{}] {} bytes", stage_name, event.done);
            if let Some(total) = event.total {
                if let Some(fraction) = event.fraction() {
                    line.push_str(&format!(" / {total} bytes ({:.0}%)", fraction * 100.0));
                }
            }
            line.push_str(&format!(" - {}", event.message));
            eprintln!("{line}");
        }
    }
}

fn default_data_root() -> PathBuf {
    if let Ok(dir) = std::env::var("MATERIAL_LINUX_DATA_ROOT") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".to_string());
    Path::new(&home).join(".local/share/material-linux")
}

fn resolve_tool(cli: &Cli) -> Option<ProotTool> {
    if let Some(proot) = &cli.proot {
        let lib_dir = cli.lib_dir.clone().or_else(|| {
            let dir = proot.parent()?;
            if dir.join("libtalloc.so").is_file() {
                Some(dir.to_path_buf())
            } else {
                None
            }
        });
        return Some(ProotTool {
            proot: proot.clone(),
            loader: cli.loader.clone(),
            loader32: None,
            lib_dir,
        });
    }
    if let Some(dir) = &cli.tool_dir {
        if let Some(mut tool) = detect_proot_tool(dir) {
            if cli.loader.is_some() {
                tool.loader = cli.loader.clone();
            }
            if cli.lib_dir.is_some() {
                tool.lib_dir = cli.lib_dir.clone();
            }
            return Some(tool);
        }
        return None;
    }
    None
}

fn print_json<T: serde::Serialize + ?Sized>(value: &T) {
    match serde_json::to_string_pretty(value) {
        Ok(text) => println!("{text}"),
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

fn report<T: serde::Serialize>(result: runtime_core::Result<T>) -> ! {
    match result {
        Ok(value) => {
            print_json(&value);
            std::process::exit(0);
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}

fn main() {
    let cli = Cli::parse();
    let data_root = cli.data_root.clone().unwrap_or_else(default_data_root);
    let manager = DistributionManager::new(&data_root);
    let tool = resolve_tool(&cli);
    let progress = StderrProgress::new();

    match &cli.command {
        Commands::Info => {
            let layout = RuntimeLayout::new(&data_root);
            let info = serde_json::json!({
                "runtime_version": runtime_core::RUNTIME_VERSION,
                "target_arch": runtime_core::TARGET_ARCH,
                "arch_supported": cfg!(target_arch = "aarch64"),
                "data_root": data_root,
                "proot_found": tool.as_ref().map(|t| t.proot.is_file()).unwrap_or(false),
                "is_root": runtime_process::is_root(),
                "free_bytes": layout.free_bytes(),
                "catalog": manager.catalog(),
                "installed": manager.list().unwrap_or_default(),
            });
            print_json(&info);
        }
        Commands::Catalog => print_json(manager.catalog()),
        Commands::Install { distro, name } => report(manager.install(distro, name, &progress)),
        Commands::Import { archive, name, sha256 } => {
            report(manager.import_archive(name, archive, sha256.as_deref(), &progress))
        }
        Commands::List => report(manager.list()),
        Commands::Remove { name } => report(manager.remove(name, &progress)),
        Commands::Storage => report(manager.storage()),
        Commands::Backup { name, out } => {
            report(manager.backup(name, out.as_deref(), &progress))
        }
        Commands::Restore { archive, name, sha256 } => {
            report(manager.restore(archive, name, sha256.as_deref(), &progress))
        }
        Commands::Verify { name } => report(manager.verify(name)),
        Commands::UpdatePlan { name } => report(manager.update_plan(name)),
        Commands::Readiness {
            name,
            wayland_bridge,
            gpu_verified,
        } => {
            let rootfs = manager.rootfs(name);
            match rootfs {
                Ok(rootfs) => {
                    let host = HostDesktopRequirements {
                        wayland_socket_bridge: *wayland_bridge,
                        gpu_acceleration_verified: *gpu_verified,
                    };
                    print_json(&inspect_desktop_readiness(&rootfs, host));
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            }
        }
        Commands::Run {
            name,
            backend,
            cwd,
            capture,
            timeout_ms,
            command,
        } => {
            let backend = match backend.as_str() {
                "proot" => BackendKind::Proot,
                "chroot" => BackendKind::Chroot,
                other => {
                    eprintln!("error: unknown backend '{other}' (use proot or chroot)");
                    std::process::exit(2);
                }
            };
            let mut req = ShellRequest::new(&data_root, name);
            req.command = command.clone();
            req.cwd = cwd.clone();
            req.tool = tool;
            req.backend = backend;
            let spec = match build_shell_spec(&req) {
                Ok(spec) => spec,
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            };
            if *capture {
                let timeout = if *timeout_ms > 0 {
                    Some(Duration::from_millis(*timeout_ms))
                } else {
                    None
                };
                match run_capture(&spec, timeout) {
                    Ok(output) => {
                        print_json(&output);
                        std::process::exit(if output.success { 0 } else { 1 });
                    }
                    Err(e) => {
                        eprintln!("error: {e}");
                        std::process::exit(1);
                    }
                }
            }
            // Interactive: forward Ctrl-C to the child, then return its status.
            let mut child = match spawn_interactive(&spec) {
                Ok(child) => child,
                Err(e) => {
                    eprintln!("error: {e}");
                    std::process::exit(1);
                }
            };
            let pid = child.id();
            let registry = runtime_process::ProcessRegistry::new(manager.layout().runs_dir());
            let _ = registry.register(pid, name, &spec.argv.join(" "));
            let status = child.wait();
            registry.unregister(pid);
            match status {
                Ok(status) => {
                    let code = status.code().unwrap_or(1);
                    std::process::exit(code);
                }
                Err(e) => {
                    eprintln!("error: waiting for session failed: {e}");
                    std::process::exit(1);
                }
            }
        }
        Commands::GpuPolicy { caps_json } => match serde_json::from_str(caps_json) {
            Ok(caps) => print_json(&runtime_graphics::select_render_path(&caps)),
            Err(e) => {
                eprintln!("error: invalid capabilities JSON: {e}");
                std::process::exit(2);
            }
        },
        Commands::AudioPlan { caps_json } => match serde_json::from_str(caps_json) {
            Ok(caps) => print_json(&runtime_audio::plan(&caps)),
            Err(e) => {
                eprintln!("error: invalid capabilities JSON: {e}");
                std::process::exit(2);
            }
        },
    }
    let _ = std::io::stderr().flush();
}
