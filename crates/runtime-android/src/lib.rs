//! JNI bridge between the Android app and the Rust runtime.
//!
//! Only the Android framework layer lives here. All heavy logic is in the
//! other runtime crates, which do not depend on JNI.
//!
//! Kotlin side: `dev.materiallinux.app.RuntimeBridge`. Every function returns
//! a JSON string, or throws `RuntimeException` with a user-readable message.
//! Calls block, so the app runs them on a background thread.

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use runtime_core::{NoProgress, RuntimeLayout};
use runtime_distribution::DistributionManager;
use runtime_process::{detect_proot_tool, run_capture, BackendKind, ProotTool};
use runtime_session::{build_shell_spec, inspect_desktop_readiness, HostDesktopRequirements, ShellRequest};
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

fn get_string(env: &mut JNIEnv, s: &JString) -> Result<String, String> {
    env.get_string(s)
        .map(|v| v.into())
        .map_err(|e| format!("invalid Java string: {e}"))
}

fn respond(env: &mut JNIEnv, result: Result<String, String>) -> jstring {
    match result {
        Ok(text) => match env.new_string(&text) {
            Ok(value) => value.into_raw(),
            Err(e) => {
                let _ = env.throw_new("java/lang/RuntimeException", format!("JNI error: {e}"));
                std::ptr::null_mut()
            }
        },
        Err(message) => {
            let _ = env.throw_new("java/lang/RuntimeException", message);
            std::ptr::null_mut()
        }
    }
}

fn json<T: Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| format!("JSON error: {e}"))
}

fn manager(data_root: &str) -> DistributionManager {
    DistributionManager::new(data_root)
}

fn tool_from_lib_dir(dir: &str) -> Option<ProotTool> {
    detect_proot_tool(Path::new(dir))
}

#[derive(Serialize)]
struct Backends {
    proot: bool,
    chroot: bool,
}

#[derive(Serialize)]
struct RuntimeInfo {
    runtime_version: &'static str,
    target_arch: &'static str,
    arch_supported: bool,
    backends: Backends,
    data_root: String,
    catalog: &'static [runtime_distribution::DistributionSpec],
    installed: Vec<runtime_distribution::InstalledDistro>,
    free_bytes: Option<u64>,
}

/// `nativeInfo(dataRoot, nativeLibDir)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeInfo(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    native_lib_dir: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let native_lib_dir = get_string(&mut env, &native_lib_dir)?;
        let layout = RuntimeLayout::new(&data_root);
        let mgr = manager(&data_root);
        let proot = tool_from_lib_dir(&native_lib_dir).is_some();
        let info = RuntimeInfo {
            runtime_version: runtime_core::RUNTIME_VERSION,
            target_arch: runtime_core::TARGET_ARCH,
            arch_supported: cfg!(target_arch = "aarch64"),
            backends: Backends {
                proot,
                chroot: runtime_process::is_root(),
            },
            data_root,
            catalog: runtime_distribution::catalog(),
            installed: mgr.list().map_err(|e| e.to_string())?,
            free_bytes: layout.free_bytes(),
        };
        json(&info)
    })();
    respond(&mut env, out)
}

/// `nativeInstall(dataRoot, distroId, instance)`.
///
/// Downloads, verifies and extracts the distribution. Blocking; can take
/// minutes for Arch Linux ARM.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeInstall(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    distro_id: JString,
    instance: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let distro_id = get_string(&mut env, &distro_id)?;
        let instance = get_string(&mut env, &instance)?;
        let meta = manager(&data_root)
            .install(&distro_id, &instance, &NoProgress)
            .map_err(|e| e.to_string())?;
        json(&meta)
    })();
    respond(&mut env, out)
}

/// `nativeRestore(dataRoot, archivePath, instance, sha256OrEmpty)`.
///
/// Imports a local rootfs archive or backup into a new instance. When
/// `sha256OrEmpty` is empty, a `.sha256` sidecar next to the archive is used
/// if it exists.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeRestore(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    archive_path: JString,
    instance: JString,
    sha256_or_empty: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let archive_path = get_string(&mut env, &archive_path)?;
        let instance = get_string(&mut env, &instance)?;
        let sha = get_string(&mut env, &sha256_or_empty)?;
        let mgr = manager(&data_root);
        let meta = if sha.trim().is_empty() {
            mgr.restore(Path::new(&archive_path), &instance, None, &NoProgress)
        } else {
            mgr.restore(Path::new(&archive_path), &instance, Some(sha.trim()), &NoProgress)
        }
        .map_err(|e| e.to_string())?;
        json(&meta)
    })();
    respond(&mut env, out)
}

/// `nativeList(dataRoot)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeList(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let list = manager(&data_root).list().map_err(|e| e.to_string())?;
        json(&list)
    })();
    respond(&mut env, out)
}

/// `nativeRemove(dataRoot, instance)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeRemove(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    instance: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let instance = get_string(&mut env, &instance)?;
        manager(&data_root)
            .remove(&instance, &NoProgress)
            .map_err(|e| e.to_string())?;
        Ok("{\"removed\":true}".to_string())
    })();
    respond(&mut env, out)
}

/// `nativeStorage(dataRoot)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeStorage(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let report = manager(&data_root).storage().map_err(|e| e.to_string())?;
        json(&report)
    })();
    respond(&mut env, out)
}

/// `nativeBackup(dataRoot, instance)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeBackup(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    instance: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let instance = get_string(&mut env, &instance)?;
        let info = manager(&data_root)
            .backup(&instance, None, &NoProgress)
            .map_err(|e| e.to_string())?;
        json(&info)
    })();
    respond(&mut env, out)
}

/// `nativeVerify(dataRoot, instance)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeVerify(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    instance: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let instance = get_string(&mut env, &instance)?;
        let report = manager(&data_root).verify(&instance).map_err(|e| e.to_string())?;
        json(&report)
    })();
    respond(&mut env, out)
}

/// `nativeUpdatePlan(dataRoot, instance)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeUpdatePlan(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    instance: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let instance = get_string(&mut env, &instance)?;
        let plan = manager(&data_root).update_plan(&instance).map_err(|e| e.to_string())?;
        json(&plan)
    })();
    respond(&mut env, out)
}

/// `nativeRunCommand(dataRoot, nativeLibDir, instance, command, timeoutMs)`.
///
/// Runs `/bin/sh -c <command>` inside the instance through PRoot and returns
/// stdout, stderr and the exit code. `timeoutMs` of 0 means 30 seconds.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeRunCommand(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    native_lib_dir: JString,
    instance: JString,
    command: JString,
    timeout_ms: jni::sys::jlong,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let native_lib_dir = get_string(&mut env, &native_lib_dir)?;
        let instance = get_string(&mut env, &instance)?;
        let command = get_string(&mut env, &command)?;
        if command.trim().is_empty() {
            return Err("command must not be empty".to_string());
        }
        let tool = tool_from_lib_dir(&native_lib_dir)
            .ok_or_else(|| "PRoot files are missing from the app's native library directory".to_string())?;
        let mut req = ShellRequest::new(&data_root, &instance);
        req.command = vec!["/bin/sh".to_string(), "-c".to_string(), command];
        req.tool = Some(tool);
        req.backend = BackendKind::Proot;
        req.termux_extensions = true;
        req.link2symlink = true;
        let spec = build_shell_spec(&req).map_err(|e| e.to_string())?;
        let timeout = if timeout_ms > 0 {
            Duration::from_millis(timeout_ms as u64)
        } else {
            Duration::from_secs(30)
        };
        let output = run_capture(&spec, Some(timeout)).map_err(|e| e.to_string())?;
        json(&output)
    })();
    respond(&mut env, out)
}

/// `nativeDesktopReadiness(dataRoot, instance, waylandBridge, gpuVerified)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeDesktopReadiness(
    mut env: JNIEnv,
    _class: JClass,
    data_root: JString,
    instance: JString,
    wayland_bridge: jni::sys::jboolean,
    gpu_verified: jni::sys::jboolean,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let data_root = get_string(&mut env, &data_root)?;
        let instance = get_string(&mut env, &instance)?;
        let rootfs = manager(&data_root)
            .rootfs(&instance)
            .map_err(|e| e.to_string())?;
        let host = HostDesktopRequirements {
            wayland_socket_bridge: wayland_bridge != 0,
            gpu_acceleration_verified: gpu_verified != 0,
        };
        let report = inspect_desktop_readiness(&rootfs, host);
        json(&report)
    })();
    respond(&mut env, out)
}

/// `nativeGpuDecision(capsJson)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeGpuDecision(
    mut env: JNIEnv,
    _class: JClass,
    caps_json: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let caps_json = get_string(&mut env, &caps_json)?;
        let caps: runtime_graphics::GpuCapabilities =
            serde_json::from_str(&caps_json).map_err(|e| format!("invalid capabilities: {e}"))?;
        let decision = runtime_graphics::select_render_path(&caps);
        json(&decision)
    })();
    respond(&mut env, out)
}

/// `nativeAudioPlan(capsJson)`.
#[no_mangle]
pub extern "system" fn Java_dev_materiallinux_app_RuntimeBridge_nativeAudioPlan(
    mut env: JNIEnv,
    _class: JClass,
    caps_json: JString,
) -> jstring {
    let out = (|| -> Result<String, String> {
        let caps_json = get_string(&mut env, &caps_json)?;
        let caps: runtime_audio::AudioCapabilities =
            serde_json::from_str(&caps_json).map_err(|e| format!("invalid capabilities: {e}"))?;
        let plan = runtime_audio::plan(&caps);
        json(&plan)
    })();
    respond(&mut env, out)
}
