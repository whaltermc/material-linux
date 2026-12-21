//! Graphics capability model and render-path policy.
//!
//! **Status:** this crate only chooses a *target* render path from capability
//! facts that the Android layer reports (Vulkan version, OpenGL ES version,
//! low-latency audio, and whether a Wayland display bridge exists). The
//! Wayland compositor and the Android native-window bridge are not
//! implemented yet (Milestones 3 and 4). [`COMPOSITOR_IMPLEMENTED`] is `false`
//! and every [`RenderDecision`] carries that fact, so no caller can mistake
//! this policy for a working accelerated desktop.
//!
//! Known Android constraints, documented in `docs/RESEARCH.md`:
//!
//! * An app can create Vulkan or EGL surfaces on its own `SurfaceView` /
//!   `SurfaceTexture`. That is not the same as exposing a GPU device node or
//!   DRM/KMS to a Linux guest.
//! * A Wayland compositor in the guest needs a host Wayland server (or a
//!   protocol bridge) that turns client buffers into Android graphics buffers,
//!   plus zero-copy sharing (dmabuf, AHardwareBuffer, external memory).
//! * PRoot does not isolate GPU device files. `/dev` is a bind of Android's
//!   `/dev`, where app access is controlled by SELinux and is normally limited
//!   to `/dev/dri/renderD*` only on devices that allow it.

use serde::{Deserialize, Serialize};

/// Wayland compositor / host bridge implementation status.
pub const COMPOSITOR_IMPLEMENTED: bool = false;

/// Capability facts collected on the Android side.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GpuCapabilities {
    /// GL_RENDERER string, when known (for example `Mali-G77 MC9`).
    pub gpu_renderer: Option<String>,
    /// Vulkan API version as reported by the platform, for example `0x00401000`
    /// for Vulkan 1.1.0. `None` when Vulkan is not available.
    pub vulkan_api_version: Option<u32>,
    /// OpenGL ES major version, for example `3`.
    pub gles_major: Option<u8>,
    pub gles_minor: Option<u8>,
    /// The app can create an EGL context on an Android surface.
    pub has_egl: bool,
    /// The app can pass an Android surface (`SurfaceView` / `SurfaceTexture`)
    /// to native code.
    pub has_native_window: bool,
    /// A Wayland host server exists that guest clients can connect to.
    pub has_wayland_host: bool,
    /// The guest can open a GPU render node (`/dev/dri/renderD*`).
    pub has_render_node: bool,
    /// The device reports low-latency audio support.
    pub low_latency_audio: bool,
}

/// Target presentation path for a future compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderPath {
    /// Vulkan with external memory / Android hardware buffers.
    VulkanExternalMemory,
    /// OpenGL ES / EGL on an Android surface, sharing textures through
    /// `SurfaceTexture` or hardware buffers.
    GlesEglExternalTexture,
    /// CPU rendering. Correct but slow; used only as a fallback.
    SoftwareFallback,
}

/// Result of the render-path policy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RenderDecision {
    pub path: RenderPath,
    /// True when the chosen path uses the GPU.
    pub accelerated: bool,
    /// Human readable reasons, in the order the rules were applied.
    pub reasons: Vec<String>,
    /// Always `false` until the compositor exists (see [`COMPOSITOR_IMPLEMENTED`]).
    pub compositor_implemented: bool,
}

fn vulkan_at_least(version: Option<u32>, major: u32, minor: u32) -> bool {
    let Some(v) = version else { return false };
    let v_major = (v >> 22) & 0x7f;
    let v_minor = (v >> 12) & 0x3ff;
    (v_major, v_minor) >= (major, minor)
}

/// Choose the target render path.
///
/// Rules, in order:
/// 1. Without an Android native window bridge there is no accelerated path.
/// 2. With a Wayland host and Vulkan 1.1+ choose `VulkanExternalMemory`.
/// 3. With a Wayland host and OpenGL ES 3.0+ choose `GlesEglExternalTexture`.
/// 4. Otherwise fall back to software rendering and explain why.
///
/// The GPU render node is reported in `reasons` but is not required for the
/// app-surface paths, because those receive GPU memory through Android APIs
/// instead of opening a device node.
pub fn select_render_path(caps: &GpuCapabilities) -> RenderDecision {
    let mut reasons = Vec::new();
    if let Some(renderer) = &caps.gpu_renderer {
        reasons.push(format!("GPU: {renderer}"));
    }
    if caps.has_render_node {
        reasons.push("guest can open a GPU render node".to_string());
    }

    if !caps.has_native_window {
        reasons.push("no Android native window bridge".to_string());
        return RenderDecision {
            path: RenderPath::SoftwareFallback,
            accelerated: false,
            reasons,
            compositor_implemented: COMPOSITOR_IMPLEMENTED,
        };
    }
    if !caps.has_wayland_host {
        reasons.push("no Wayland host bridge for guest clients".to_string());
        return RenderDecision {
            path: RenderPath::SoftwareFallback,
            accelerated: false,
            reasons,
            compositor_implemented: COMPOSITOR_IMPLEMENTED,
        };
    }
    if vulkan_at_least(caps.vulkan_api_version, 1, 1) {
        reasons.push("Vulkan 1.1 or newer is available".to_string());
        return RenderDecision {
            path: RenderPath::VulkanExternalMemory,
            accelerated: true,
            reasons,
            compositor_implemented: COMPOSITOR_IMPLEMENTED,
        };
    }
    if caps.gles_major.unwrap_or(0) >= 3 {
        reasons.push(format!(
            "OpenGL ES {}.{} is available, Vulkan 1.1 is not",
            caps.gles_major.unwrap_or(0),
            caps.gles_minor.unwrap_or(0)
        ));
        return RenderDecision {
            path: RenderPath::GlesEglExternalTexture,
            accelerated: true,
            reasons,
            compositor_implemented: COMPOSITOR_IMPLEMENTED,
        };
    }
    reasons.push("neither Vulkan 1.1 nor OpenGL ES 3.0 is available".to_string());
    RenderDecision {
        path: RenderPath::SoftwareFallback,
        accelerated: false,
        reasons,
        compositor_implemented: COMPOSITOR_IMPLEMENTED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mali() -> GpuCapabilities {
        GpuCapabilities {
            gpu_renderer: Some("Mali-G77 MC9".into()),
            vulkan_api_version: Some(0x00401000),
            gles_major: Some(3),
            gles_minor: Some(2),
            has_egl: true,
            has_native_window: true,
            has_wayland_host: true,
            has_render_node: false,
            low_latency_audio: true,
        }
    }

    #[test]
    fn vulkan_when_all_bridges_exist() {
        let d = select_render_path(&mali());
        assert_eq!(d.path, RenderPath::VulkanExternalMemory);
        assert!(d.accelerated);
        assert!(!d.compositor_implemented);
        assert!(d.reasons.iter().any(|r| r.contains("Mali-G77 MC9")));
    }

    #[test]
    fn gles_when_vulkan_is_old() {
        let mut caps = mali();
        caps.vulkan_api_version = Some(0x00400000); // Vulkan 1.0
        let d = select_render_path(&caps);
        assert_eq!(d.path, RenderPath::GlesEglExternalTexture);
        assert!(d.accelerated);
    }

    #[test]
    fn software_without_wayland_bridge_even_with_vulkan() {
        let mut caps = mali();
        caps.has_wayland_host = false;
        let d = select_render_path(&caps);
        assert_eq!(d.path, RenderPath::SoftwareFallback);
        assert!(!d.accelerated);
        assert!(d.reasons.iter().any(|r| r.contains("Wayland host")));
    }

    #[test]
    fn software_without_native_window() {
        let mut caps = mali();
        caps.has_native_window = false;
        assert_eq!(select_render_path(&caps).path, RenderPath::SoftwareFallback);
    }

    #[test]
    fn version_encoding() {
        assert!(vulkan_at_least(Some(0x00401000), 1, 1));
        assert!(!vulkan_at_least(Some(0x00400000), 1, 1));
        assert!(vulkan_at_least(Some(0x00402000), 1, 2));
        assert!(!vulkan_at_least(None, 1, 1));
    }
}
