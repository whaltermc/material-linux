//! Audio bridge planning.
//!
//! **Status:** planning only. The Android app reports audio capabilities
//! (AAudio available, low-latency output, native sample rate), and this crate
//! derives the parameters a future bridge should use. No audio is carried
//! between a Linux guest and Android yet; the bridge is Milestone 5 work.
//!
//! Intended design (see `docs/RESEARCH.md`): a small PulseAudio/PipeWire
//! client in the guest writes PCM to a host stream, and a native (NDK) Android
//! output built on AAudio or Oboe plays it with a low-latency buffer.

use serde::{Deserialize, Serialize};

/// Audio bridge implementation status.
pub const AUDIO_BRIDGE_IMPLEMENTED: bool = false;

/// Capability facts collected on the Android side.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioCapabilities {
    /// AAudio API is present (Android 8.0+).
    pub aaudio: bool,
    /// Oboe library is bundled with the app.
    pub oboe: bool,
    /// The device reports low-latency audio support.
    pub low_latency: bool,
    /// Native output sample rate in Hz, for example 48000.
    pub sample_rate_hz: u32,
    /// Frames per burst recommended by the platform. 0 means unknown.
    pub frames_per_burst: u32,
}

impl Default for AudioCapabilities {
    fn default() -> Self {
        Self {
            aaudio: true,
            oboe: false,
            low_latency: false,
            sample_rate_hz: 48_000,
            frames_per_burst: 0,
        }
    }
}

/// Audio server run inside the guest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioBridge {
    /// PulseAudio protocol served by PipeWire's pulse layer.
    PipeWirePulse,
    /// PulseAudio server.
    PulseAudio,
    /// No guest audio server.
    None,
}

/// Planned audio pipeline parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AudioPlan {
    pub bridge: AudioBridge,
    /// Host output API that the bridge should use.
    pub host_output: &'static str,
    pub sample_rate_hz: u32,
    pub frames_per_burst: u32,
    pub low_latency: bool,
    pub bridge_implemented: bool,
    pub note: String,
}

/// Decide which host output and buffer sizes to target.
pub fn plan(caps: &AudioCapabilities) -> AudioPlan {
    let (bridge, host_output) = if caps.oboe {
        (AudioBridge::PulseAudio, "Oboe")
    } else if caps.aaudio {
        (AudioBridge::PulseAudio, "AAudio")
    } else {
        (AudioBridge::None, "none")
    };
    let sample_rate_hz = match caps.sample_rate_hz {
        8_000..=192_000 => caps.sample_rate_hz,
        _ => 48_000,
    };
    let frames_per_burst = if caps.frames_per_burst > 0 {
        caps.frames_per_burst
    } else if caps.low_latency {
        192
    } else {
        512
    };
    let note = if bridge == AudioBridge::None {
        "No AAudio or Oboe output is available; guest audio is disabled.".to_string()
    } else {
        format!(
            "Target: guest PulseAudio -> {host_output} at {sample_rate_hz} Hz, {frames_per_burst} frames per burst. The host stream is not implemented yet (Milestone 5)."
        )
    };
    AudioPlan {
        bridge,
        host_output,
        sample_rate_hz,
        frames_per_burst,
        low_latency: caps.low_latency,
        bridge_implemented: AUDIO_BRIDGE_IMPLEMENTED,
        note,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_oboe_then_aaudio() {
        let mut caps = AudioCapabilities::default();
        let p = plan(&caps);
        assert_eq!(p.host_output, "AAudio");
        assert_eq!(p.bridge, AudioBridge::PulseAudio);
        assert!(!p.bridge_implemented);

        caps.oboe = true;
        assert_eq!(plan(&caps).host_output, "Oboe");

        caps.oboe = false;
        caps.aaudio = false;
        let none = plan(&caps);
        assert_eq!(none.bridge, AudioBridge::None);
        assert_eq!(none.host_output, "none");
    }

    #[test]
    fn clamps_odd_sample_rates_and_picks_burst_size() {
        let mut caps = AudioCapabilities::default();
        caps.sample_rate_hz = 0;
        caps.low_latency = true;
        let p = plan(&caps);
        assert_eq!(p.sample_rate_hz, 48_000);
        assert_eq!(p.frames_per_burst, 192);

        caps.low_latency = false;
        assert_eq!(plan(&caps).frames_per_burst, 512);
    }
}
