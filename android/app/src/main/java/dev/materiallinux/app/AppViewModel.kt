package dev.materiallinux.app

import android.app.Application
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.materiallinux.app.ui.formatBytes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

class AppViewModel(application: Application) : AndroidViewModel(application) {

    private val dataRoot = File(application.filesDir, "runtime").absolutePath
    private val nativeLibDir = application.applicationInfo.nativeLibraryDir

    data class UiState(
        val loading: Boolean = true,
        val busy: String? = null,
        val message: String? = null,
        val info: RuntimeInfo? = null,
        val storage: StorageReport? = null,
        val gpuDecision: RenderDecision? = null,
        val audioPlan: AudioPlan? = null,
        val readiness: DesktopReadiness? = null,
        val readinessInstance: String? = null,
        val consoleInstance: String? = null,
        val consoleOutput: String = "",
        val consoleRunning: Boolean = false,
        val updatePlan: UpdatePlan? = null,
    )

    private val _state = MutableStateFlow(UiState())
    val state: StateFlow<UiState> = _state.asStateFlow()

    init {
        refresh()
    }

    fun clearMessage() {
        _state.update { it.copy(message = null) }
    }

    fun dismissUpdatePlan() {
        _state.update { it.copy(updatePlan = null) }
    }

    fun refresh() {
        viewModelScope.launch {
            _state.update { it.copy(loading = it.info == null) }
            val result = runCatching {
                withContext(Dispatchers.IO) {
                    val app = getApplication<Application>()
                    val info = Json.runtimeInfo(RuntimeBridge.nativeInfo(dataRoot, nativeLibDir))
                    val storage = Json.storage(RuntimeBridge.nativeStorage(dataRoot))
                    val decision = Json.renderDecision(
                        RuntimeBridge.nativeGpuDecision(DeviceCapabilities.gpuCapabilitiesJson(app))
                    )
                    val audio = Json.audioPlan(
                        RuntimeBridge.nativeAudioPlan(DeviceCapabilities.audioCapabilitiesJson(app))
                    )
                    Triple(info, storage, Pair(decision, audio))
                }
            }
            result.onSuccess { (info, storage, plans) ->
                _state.update {
                    it.copy(
                        loading = false,
                        info = info,
                        storage = storage,
                        gpuDecision = plans.first,
                        audioPlan = plans.second,
                        consoleInstance = it.consoleInstance?.takeIf { name ->
                            info.installed.any { installed -> installed.name == name }
                        } ?: info.installed.firstOrNull()?.name,
                    )
                }
                val selected = _state.value.consoleInstance
                if (selected != null) loadReadiness(selected)
            }.onFailure { error ->
                _state.update { it.copy(loading = false, message = error.message ?: "Could not load runtime info") }
            }
        }
    }

    private fun <T> backgroundBusy(label: String, block: () -> T, onDone: (T) -> Unit) {
        viewModelScope.launch {
            _state.update { it.copy(busy = label) }
            val result = runCatching { withContext(Dispatchers.IO) { block() } }
            result.onSuccess { value ->
                _state.update { it.copy(busy = null) }
                onDone(value)
            }.onFailure { error ->
                _state.update { it.copy(busy = null, message = error.message ?: "Operation failed") }
            }
        }
    }

    fun install(distro: DistroSpec, instanceName: String) {
        val name = instanceName.trim()
        backgroundBusy(
            label = "Installing ${distro.name} as \"$name\"...\nDownloading, verifying and extracting. This can take a few minutes.",
            block = { Json.installedDistro(org.json.JSONObject(RuntimeBridge.nativeInstall(dataRoot, distro.id, name))) },
        ) { meta ->
            _state.update { it.copy(message = "Installed ${meta.distroName} as \"${meta.name}\"") }
            refresh()
        }
    }

    fun restoreFromUri(uri: Uri, instanceName: String) {
        val name = instanceName.trim()
        backgroundBusy(
            label = "Restoring \"$name\" from archive...",
            block = {
                val app = getApplication<Application>()
                val target = File(app.cacheDir, "restore-${System.currentTimeMillis()}.tar.gz")
                app.contentResolver.openInputStream(uri)?.use { input ->
                    target.outputStream().use { output -> input.copyTo(output) }
                } ?: error("Could not open the selected file")
                val json = RuntimeBridge.nativeRestore(dataRoot, target.absolutePath, name, "")
                target.delete()
                Json.installedDistro(org.json.JSONObject(json))
            },
        ) { meta ->
            _state.update { it.copy(message = "Restored ${meta.distroName} as \"${meta.name}\"") }
            refresh()
        }
    }

    fun remove(instance: String) {
        backgroundBusy(label = "Removing \"$instance\"...", block = { RuntimeBridge.nativeRemove(dataRoot, instance) }) {
            _state.update {
                it.copy(
                    message = "Removed \"$instance\". Backups are kept.",
                    consoleInstance = if (it.consoleInstance == instance) null else it.consoleInstance,
                    readiness = if (it.readinessInstance == instance) null else it.readiness,
                )
            }
            refresh()
        }
    }

    fun backup(instance: String) {
        backgroundBusy(label = "Backing up \"$instance\"...", block = { Json.backupInfo(RuntimeBridge.nativeBackup(dataRoot, instance)) }) { info ->
            _state.update {
                it.copy(message = "Backup saved to ${info.archive} (${formatBytes(info.bytes)})")
            }
            refresh()
        }
    }

    fun verify(instance: String) {
        backgroundBusy(label = "Checking \"$instance\"...", block = { Json.verifyReport(RuntimeBridge.nativeVerify(dataRoot, instance)) }) { report ->
            val text = buildString {
                append("rootfs: ")
                append(if (report.rootfsPresent) "present" else "missing")
                append("; shell: ")
                append(if (report.shellPresent) (report.shellPath ?: "ok") else "missing")
                append("; catalog checksum: ")
                append(
                    when (report.matchesCatalogArtifact) {
                        true -> "matches"
                        false -> "differs (imported or restored)"
                        null -> "unknown distribution"
                    }
                )
            }
            _state.update { it.copy(message = text) }
        }
    }

    fun showUpdatePlan(instance: String) {
        backgroundBusy(label = "Reading update command...", block = { Json.updatePlan(RuntimeBridge.nativeUpdatePlan(dataRoot, instance)) }) { plan ->
            _state.update { it.copy(updatePlan = plan) }
        }
    }

    fun selectConsoleInstance(instance: String) {
        _state.update { it.copy(consoleInstance = instance) }
        loadReadiness(instance)
    }

    fun loadReadiness(instance: String) {
        backgroundBusy(label = "Inspecting \"$instance\"...", block = {
            Json.desktopReadiness(RuntimeBridge.nativeDesktopReadiness(dataRoot, instance, false, false))
        }) { report ->
            _state.update { it.copy(readiness = report, readinessInstance = instance) }
        }
    }

    fun runCommand(command: String) {
        val instance = _state.value.consoleInstance ?: return
        if (command.isBlank()) return
        viewModelScope.launch {
            _state.update { it.copy(consoleRunning = true) }
            val result = runCatching {
                withContext(Dispatchers.IO) {
                    Json.runOutput(RuntimeBridge.nativeRunCommand(dataRoot, nativeLibDir, instance, command, 30_000))
                }
            }
            result.onSuccess { output ->
                val text = buildString {
                    append("$ ").append(command).append('\n')
                    if (output.stdout.isNotEmpty()) append(output.stdout.trimEnd()).append('\n')
                    if (output.stderr.isNotEmpty()) append(output.stderr.trimEnd()).append('\n')
                    if (output.timedOut) append("[timed out after 30 seconds]\n")
                    append("[exit code ${output.exitCode ?: "signal"} in ${output.durationMs} ms]")
                }
                _state.update { it.copy(consoleRunning = false, consoleOutput = text) }
            }.onFailure { error ->
                _state.update {
                    it.copy(
                        consoleRunning = false,
                        consoleOutput = "$ $command\n[error] ${error.message ?: "command failed"}",
                    )
                }
            }
        }
    }
}
