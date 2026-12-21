package dev.materiallinux.app

import android.app.ActivityManager
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioManager
import android.os.Build
import org.json.JSONObject
import java.io.File

/** Reads platform capability facts and formats them for the Rust policy crates. */
object DeviceCapabilities {

    /**
     * Facts the runtime uses to pick a target render path.
     *
     * `has_wayland_host` is always false today: the app does not provide a
     * Wayland display bridge yet. `has_render_node` only reports whether
     * `/dev/dri` is visible; it does not test that the node can be opened.
     */
    fun gpuCapabilitiesJson(context: Context): String {
        val pm = context.packageManager
        val am = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager

        val gles = am.deviceConfigurationInfo.glEsVersion ?: ""
        val glesParts = gles.split(".").mapNotNull { it.trim().toIntOrNull() }

        var vulkanVersion: Int? = null
        pm.systemAvailableFeatures?.forEach { feature ->
            if (feature.name == PackageManager.FEATURE_VULKAN_HARDWARE_VERSION) {
                vulkanVersion = feature.version
            }
        }

        val renderNode = File("/dev/dri").list()?.any { it.startsWith("renderD") } == true

        return JSONObject()
            .put("gpu_renderer", JSONObject.NULL)
            .put("vulkan_api_version", vulkanVersion ?: JSONObject.NULL)
            .put("gles_major", glesParts.getOrNull(0) ?: JSONObject.NULL)
            .put("gles_minor", glesParts.getOrNull(1) ?: JSONObject.NULL)
            .put("has_egl", true)
            .put("has_native_window", true)
            .put("has_wayland_host", false)
            .put("has_render_node", renderNode)
            .put("low_latency_audio", pm.hasSystemFeature(PackageManager.FEATURE_AUDIO_LOW_LATENCY))
            .toString()
    }

    /** Facts the runtime uses to plan the audio bridge. */
    fun audioCapabilitiesJson(context: Context): String {
        val pm = context.packageManager
        val audio = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
        val sampleRate = audio?.getProperty(AudioManager.PROPERTY_OUTPUT_SAMPLE_RATE)?.toIntOrNull() ?: 48000
        val burst = audio?.getProperty(AudioManager.PROPERTY_OUTPUT_FRAMES_PER_BUFFER)?.toIntOrNull() ?: 0
        return JSONObject()
            .put("aaudio", Build.VERSION.SDK_INT >= Build.VERSION_CODES.O)
            .put("oboe", false)
            .put("low_latency", pm.hasSystemFeature(PackageManager.FEATURE_AUDIO_LOW_LATENCY))
            .put("sample_rate_hz", sampleRate)
            .put("frames_per_burst", burst)
            .toString()
    }
}
