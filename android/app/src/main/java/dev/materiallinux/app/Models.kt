package dev.materiallinux.app

import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject

/** Data classes that mirror the JSON returned by the Rust runtime. */

data class Artifact(
    val url: String,
    val fileName: String,
    val sha256: String,
    val sizeBytes: Long,
    val format: String,
)

data class DistroSpec(
    val id: String,
    val name: String,
    val summary: String,
    val release: String,
    val version: String,
    val architecture: String,
    val artifact: Artifact,
    val defaultShell: String,
)

data class InstalledDistro(
    val name: String,
    val distroId: String,
    val distroName: String,
    val release: String,
    val version: String,
    val installedAtUnix: Long,
    val archiveSha256: String,
    val archiveBytes: Long,
    val source: String,
)

data class RuntimeInfo(
    val runtimeVersion: String,
    val targetArch: String,
    val archSupported: Boolean,
    val prootAvailable: Boolean,
    val chrootAvailable: Boolean,
    val dataRoot: String,
    val catalog: List<DistroSpec>,
    val installed: List<InstalledDistro>,
    val freeBytes: Long?,
)

data class InstanceUsage(
    val name: String,
    val rootfsBytes: Long,
    val backupBytes: Long,
)

data class StorageReport(
    val totalBytes: Long,
    val rootfsBytes: Long,
    val backupsBytes: Long,
    val cacheBytes: Long,
    val freeBytes: Long?,
    val instances: List<InstanceUsage>,
)

data class RunOutput(
    val exitCode: Int?,
    val success: Boolean,
    val timedOut: Boolean,
    val stdout: String,
    val stderr: String,
    val durationMs: Long,
)

data class BackupInfo(
    val instance: String,
    val archive: String,
    val sha256: String,
    val bytes: Long,
)

data class UpdatePlan(
    val command: List<String>,
    val note: String,
)

data class VerifyReport(
    val rootfsPresent: Boolean,
    val osRelease: String?,
    val shellPath: String?,
    val shellPresent: Boolean,
    val matchesCatalogArtifact: Boolean?,
)

data class RenderDecision(
    val path: String,
    val accelerated: Boolean,
    val reasons: List<String>,
    val compositorImplemented: Boolean,
)

data class AudioPlan(
    val bridge: String,
    val hostOutput: String,
    val sampleRateHz: Int,
    val framesPerBurst: Int,
    val lowLatency: Boolean,
    val bridgeImplemented: Boolean,
    val note: String,
)

data class DesktopReadiness(
    val hyprlandBinary: Boolean,
    val waylandCompositors: List<String>,
    val waylandSessions: List<String>,
    val xwaylandBinary: Boolean,
    val dbusLaunchBinary: Boolean,
    val canStartDesktop: Boolean,
    val assessment: String,
)

data class OperationStatus(
    val stage: String,
    val done: Long,
    val total: Long?,
    val message: String,
    val fraction: Float?,
    val cancelled: Boolean,
)

data class SessionStart(
    val sessionId: Long,
    val pid: Long,
)

data class TerminalRead(
    val data: ByteArray,
    val eof: Boolean,
    val exitCode: Int?,
    val running: Boolean,
)

object Json {
    private fun JSONObject.stringOrNull(key: String): String? =
        if (isNull(key)) null else optString(key).takeIf { it.isNotEmpty() }

    private fun JSONObject.longOrNull(key: String): Long? =
        if (isNull(key) || !has(key)) null else optLong(key)

    private fun JSONArray.strings(): List<String> {
        val out = ArrayList<String>(length())
        for (i in 0 until length()) out.add(optString(i))
        return out
    }

    fun runtimeInfo(text: String): RuntimeInfo {
        val o = JSONObject(text)
        val backends = o.optJSONObject("backends") ?: JSONObject()
        val catalog = o.optJSONArray("catalog") ?: JSONArray()
        val installed = o.optJSONArray("installed") ?: JSONArray()
        return RuntimeInfo(
            runtimeVersion = o.optString("runtime_version"),
            targetArch = o.optString("target_arch"),
            archSupported = o.optBoolean("arch_supported"),
            prootAvailable = backends.optBoolean("proot"),
            chrootAvailable = backends.optBoolean("chroot"),
            dataRoot = o.optString("data_root"),
            catalog = (0 until catalog.length()).map { distroSpec(catalog.getJSONObject(it)) },
            installed = (0 until installed.length()).map { installedDistro(installed.getJSONObject(it)) },
            freeBytes = o.longOrNull("free_bytes"),
        )
    }

    fun distroSpec(o: JSONObject): DistroSpec {
        val a = o.getJSONObject("artifact")
        return DistroSpec(
            id = o.getString("id"),
            name = o.getString("name"),
            summary = o.optString("summary"),
            release = o.optString("release"),
            version = o.optString("version"),
            architecture = o.optString("architecture"),
            artifact = Artifact(
                url = a.optString("url"),
                fileName = a.optString("file_name"),
                sha256 = a.optString("sha256"),
                sizeBytes = a.optLong("size_bytes"),
                format = a.optString("format"),
            ),
            defaultShell = o.optString("default_shell"),
        )
    }

    fun installedDistro(o: JSONObject): InstalledDistro = InstalledDistro(
        name = o.getString("name"),
        distroId = o.optString("distro_id"),
        distroName = o.optString("distro_name"),
        release = o.optString("release"),
        version = o.optString("version"),
        installedAtUnix = o.optLong("installed_at_unix"),
        archiveSha256 = o.optString("archive_sha256"),
        archiveBytes = o.optLong("archive_bytes"),
        source = o.optString("source"),
    )

    fun installedList(text: String): List<InstalledDistro> {
        val arr = JSONArray(text)
        return (0 until arr.length()).map { installedDistro(arr.getJSONObject(it)) }
    }

    fun storage(text: String): StorageReport {
        val o = JSONObject(text)
        val arr = o.optJSONArray("instances") ?: JSONArray()
        return StorageReport(
            totalBytes = o.optLong("total_instances_bytes"),
            rootfsBytes = o.optLong("rootfs_bytes"),
            backupsBytes = o.optLong("backups_bytes"),
            cacheBytes = o.optLong("cache_bytes"),
            freeBytes = o.longOrNull("free_bytes"),
            instances = (0 until arr.length()).map {
                val i = arr.getJSONObject(it)
                InstanceUsage(
                    name = i.optString("name"),
                    rootfsBytes = i.optLong("rootfs_bytes"),
                    backupBytes = i.optLong("backup_bytes"),
                )
            },
        )
    }

    fun runOutput(text: String): RunOutput {
        val o = JSONObject(text)
        return RunOutput(
            exitCode = if (o.isNull("exit_code")) null else o.optInt("exit_code"),
            success = o.optBoolean("success"),
            timedOut = o.optBoolean("timed_out"),
            stdout = o.optString("stdout"),
            stderr = o.optString("stderr"),
            durationMs = o.optLong("duration_ms"),
        )
    }

    fun backupInfo(text: String): BackupInfo {
        val o = JSONObject(text)
        return BackupInfo(
            instance = o.optString("instance"),
            archive = o.optString("archive"),
            sha256 = o.optString("sha256"),
            bytes = o.optLong("bytes"),
        )
    }

    fun updatePlan(text: String): UpdatePlan {
        val o = JSONObject(text)
        val arr = o.optJSONArray("command") ?: JSONArray()
        return UpdatePlan(command = arr.strings(), note = o.optString("note"))
    }

    fun verifyReport(text: String): VerifyReport {
        val o = JSONObject(text)
        return VerifyReport(
            rootfsPresent = o.optBoolean("rootfs_present"),
            osRelease = o.stringOrNull("os_release"),
            shellPath = o.stringOrNull("shell_path"),
            shellPresent = o.optBoolean("shell_present"),
            matchesCatalogArtifact = if (o.isNull("matches_catalog_artifact")) null else o.optBoolean("matches_catalog_artifact"),
        )
    }

    fun renderDecision(text: String): RenderDecision {
        val o = JSONObject(text)
        val reasons = o.optJSONArray("reasons") ?: JSONArray()
        return RenderDecision(
            path = o.optString("path"),
            accelerated = o.optBoolean("accelerated"),
            reasons = reasons.strings(),
            compositorImplemented = o.optBoolean("compositor_implemented"),
        )
    }

    fun audioPlan(text: String): AudioPlan {
        val o = JSONObject(text)
        return AudioPlan(
            bridge = o.optString("bridge"),
            hostOutput = o.optString("host_output"),
            sampleRateHz = o.optInt("sample_rate_hz"),
            framesPerBurst = o.optInt("frames_per_burst"),
            lowLatency = o.optBoolean("low_latency"),
            bridgeImplemented = o.optBoolean("bridge_implemented"),
            note = o.optString("note"),
        )
    }

    fun operationStatus(text: String): OperationStatus {
        val o = JSONObject(text)
        return OperationStatus(
            stage = o.optString("stage"),
            done = o.optLong("done"),
            total = o.longOrNull("total"),
            message = o.optString("message"),
            fraction = if (o.isNull("fraction") || !o.has("fraction")) null else o.optDouble("fraction").toFloat(),
            cancelled = o.optBoolean("cancelled"),
        )
    }

    fun sessionStart(text: String): SessionStart {
        val o = JSONObject(text)
        return SessionStart(sessionId = o.optLong("session_id"), pid = o.optLong("pid"))
    }

    fun terminalRead(text: String): TerminalRead {
        val o = JSONObject(text)
        val encoded = o.optString("data")
        return TerminalRead(
            data = if (encoded.isEmpty()) ByteArray(0) else Base64.decode(encoded, Base64.DEFAULT),
            eof = o.optBoolean("eof"),
            exitCode = if (o.isNull("exit_code")) null else o.optInt("exit_code"),
            running = o.optBoolean("running"),
        )
    }

    fun desktopReadiness(text: String): DesktopReadiness {
        val o = JSONObject(text)
        return DesktopReadiness(
            hyprlandBinary = o.optBoolean("hyprland_binary"),
            waylandCompositors = (o.optJSONArray("wayland_compositors") ?: JSONArray()).strings(),
            waylandSessions = (o.optJSONArray("wayland_sessions") ?: JSONArray()).strings(),
            xwaylandBinary = o.optBoolean("xwayland_binary"),
            dbusLaunchBinary = o.optBoolean("dbus_launch_binary"),
            canStartDesktop = o.optBoolean("can_start_desktop"),
            assessment = o.optString("assessment"),
        )
    }
}
