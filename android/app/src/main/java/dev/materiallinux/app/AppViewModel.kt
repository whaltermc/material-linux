package dev.materiallinux.app

import android.app.Application
import android.net.Uri
import android.util.Base64
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import dev.materiallinux.app.ui.formatBytes
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

class AppViewModel(application: Application) : AndroidViewModel(application) {

    private val dataRoot = File(application.filesDir, "runtime").absolutePath
    private val nativeLibDir = application.applicationInfo.nativeLibraryDir

    data class UiState(
        val loading: Boolean = true,
        val busy: String? = null,
        val busyCancellable: Boolean = false,
        val operation: OperationStatus? = null,
        val message: String? = null,
        val info: RuntimeInfo? = null,
        val storage: StorageReport? = null,
        val gpuDecision: RenderDecision? = null,
        val audioPlan: AudioPlan? = null,
        val readiness: DesktopReadiness? = null,
        val readinessInstance: String? = null,
        val consoleInstance: String? = null,
        val updatePlan: UpdatePlan? = null,
        // Interactive terminal
        val terminalInstance: String? = null,
        val terminalRunning: Boolean = false,
        val terminalOutput: String = "",
        val terminalExitCode: Int? = null,
        val terminalError: String? = null,
        val terminalRows: Int = 24,
        val terminalCols: Int = 80,
    )

    private sealed interface TerminalAction {
        data class Write(val bytes: ByteArray) : TerminalAction
        data class Resize(val rows: Int, val cols: Int) : TerminalAction
    }

    private val _state = MutableStateFlow(UiState())
    val state: StateFlow<UiState> = _state.asStateFlow()

    private var activeOperationId: Long = 0L
    private var activeSessionId: Long = 0L
    private var terminalJob: Job? = null
    private var terminalChannel: Channel<TerminalAction>? = null
    private var terminalBuffer = TerminalBuffer()
    private var terminalCarry = ByteArray(0)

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

    /**
     * Runs one blocking runtime call on an IO thread. When [cancellable] is
     * true, a progress record is created, the foreground service keeps the
     * process alive, progress is polled into [UiState.operation], and the
     * overlay offers a Cancel button.
     */
    private fun <T> backgroundBusy(
        label: String,
        cancellable: Boolean,
        block: (Long) -> T,
        onDone: (T) -> Unit,
    ) {
        viewModelScope.launch {
            val app = getApplication<Application>()
            val opId = if (cancellable) {
                withContext(Dispatchers.IO) { runCatching { RuntimeBridge.nativeOperationCreate() }.getOrDefault(0L) }
            } else {
                0L
            }
            activeOperationId = opId
            _state.update { it.copy(busy = label, busyCancellable = opId > 0L, operation = null) }
            if (opId > 0L) {
                runCatching { RuntimeWorkService.start(app, label.substringBefore('\n')) }
            }
            val poller = if (opId > 0L) {
                launch {
                    var lastText = ""
                    while (isActive) {
                        delay(250)
                        runCatching {
                            withContext(Dispatchers.IO) { Json.operationStatus(RuntimeBridge.nativeOperationStatus(opId)) }
                        }.onSuccess { status ->
                            _state.update { it.copy(operation = status) }
                            if (status.message.isNotEmpty() && status.message != lastText) {
                                lastText = status.message
                                RuntimeWorkService.update(app, "Material Linux: ${status.message}")
                            }
                        }
                    }
                }
            } else {
                null
            }
            val result = runCatching { withContext(Dispatchers.IO) { block(opId) } }
            poller?.cancel()
            if (opId > 0L) {
                withContext(Dispatchers.IO) { runCatching { RuntimeBridge.nativeOperationRelease(opId) } }
                runCatching { RuntimeWorkService.stop(app) }
            }
            activeOperationId = 0L
            _state.update { it.copy(busy = null, busyCancellable = false, operation = null) }
            result.onSuccess { value ->
                onDone(value)
            }.onFailure { error ->
                val text = error.message ?: "Operation failed"
                if (text.contains("cancelled", ignoreCase = true)) {
                    _state.update { it.copy(message = "Operation cancelled. Partial files were removed.") }
                    refresh()
                } else {
                    _state.update { it.copy(message = text) }
                    if (label.startsWith("Installing") || label.startsWith("Restoring")) refresh()
                }
            }
        }
    }

    /** Ask the running operation to stop. The worker cleans up its partial files. */
    fun cancelOperation() {
        val id = activeOperationId
        if (id == 0L) return
        viewModelScope.launch {
            withContext(Dispatchers.IO) { runCatching { RuntimeBridge.nativeOperationCancel(id) } }
        }
    }

    fun install(distro: DistroSpec, instanceName: String) {
        val name = instanceName.trim()
        backgroundBusy(
            label = "Installing ${distro.name} as \"$name\"\nDownloading, verifying and extracting. This can take a few minutes.",
            cancellable = true,
            block = { opId ->
                Json.installedDistro(org.json.JSONObject(RuntimeBridge.nativeInstall(dataRoot, distro.id, name, opId)))
            },
        ) { meta ->
            _state.update { it.copy(message = "Installed ${meta.distroName} as \"${meta.name}\"") }
            refresh()
        }
    }

    fun restoreFromUri(uri: Uri, instanceName: String) {
        val name = instanceName.trim()
        backgroundBusy(
            label = "Restoring \"$name\" from archive...",
            cancellable = true,
            block = { opId ->
                val app = getApplication<Application>()
                val target = File(app.cacheDir, "restore-${System.currentTimeMillis()}.tar.gz")
                app.contentResolver.openInputStream(uri)?.use { input ->
                    target.outputStream().use { output -> input.copyTo(output) }
                } ?: error("Could not open the selected file")
                val json = RuntimeBridge.nativeRestore(dataRoot, target.absolutePath, name, "", opId)
                target.delete()
                Json.installedDistro(org.json.JSONObject(json))
            },
        ) { meta ->
            _state.update { it.copy(message = "Restored ${meta.distroName} as \"${meta.name}\"") }
            refresh()
        }
    }

    fun remove(instance: String) {
        if (_state.value.terminalInstance == instance || _state.value.consoleInstance == instance) {
            stopTerminal()
        }
        backgroundBusy(
            label = "Removing \"$instance\"...",
            cancellable = false,
            block = { RuntimeBridge.nativeRemove(dataRoot, instance) },
        ) {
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
        backgroundBusy(
            label = "Backing up \"$instance\"...",
            cancellable = true,
            block = { opId -> Json.backupInfo(RuntimeBridge.nativeBackup(dataRoot, instance, opId)) },
        ) { info ->
            _state.update {
                it.copy(message = "Backup saved to ${info.archive} (${formatBytes(info.bytes)})")
            }
            refresh()
        }
    }

    fun verify(instance: String) {
        backgroundBusy(
            label = "Checking \"$instance\"...",
            cancellable = false,
            block = { Json.verifyReport(RuntimeBridge.nativeVerify(dataRoot, instance)) },
        ) { report ->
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
        backgroundBusy(
            label = "Reading update command...",
            cancellable = false,
            block = { Json.updatePlan(RuntimeBridge.nativeUpdatePlan(dataRoot, instance)) },
        ) { plan ->
            _state.update { it.copy(updatePlan = plan) }
        }
    }

    fun selectConsoleInstance(instance: String) {
        if (_state.value.terminalInstance != null || _state.value.terminalRunning) {
            stopTerminal()
        }
        _state.update { it.copy(consoleInstance = instance) }
        loadReadiness(instance)
    }

    fun loadReadiness(instance: String) {
        backgroundBusy(
            label = "Inspecting \"$instance\"...",
            cancellable = false,
            block = { Json.desktopReadiness(RuntimeBridge.nativeDesktopReadiness(dataRoot, instance, false, false)) },
        ) { report ->
            _state.update { it.copy(readiness = report, readinessInstance = instance) }
        }
    }

    // ---------------------------------------------------------------------
    // Interactive terminal (PTY sessions)
    // ---------------------------------------------------------------------

    fun startTerminal() {
        val instance = _state.value.consoleInstance ?: return
        stopTerminal()
        terminalBuffer = TerminalBuffer()
        terminalCarry = ByteArray(0)
        val rows = _state.value.terminalRows
        val cols = _state.value.terminalCols
        _state.update {
            it.copy(
                terminalInstance = instance,
                terminalRunning = true,
                terminalOutput = "",
                terminalExitCode = null,
                terminalError = null,
            )
        }
        val channel = Channel<TerminalAction>(Channel.UNLIMITED)
        terminalChannel = channel
        terminalJob = viewModelScope.launch {
            val started = withContext(Dispatchers.IO) {
                runCatching {
                    Json.sessionStart(RuntimeBridge.nativeSessionStart(dataRoot, nativeLibDir, instance, rows, cols))
                }
            }
            val session = started.getOrElse { error ->
                terminalChannel = null
                _state.update {
                    it.copy(
                        terminalRunning = false,
                        terminalError = error.message ?: "Could not start the terminal",
                    )
                }
                return@launch
            }
            val id = session.sessionId
            activeSessionId = id
            val writer = launch(Dispatchers.IO) {
                for (action in channel) {
                    when (action) {
                        is TerminalAction.Write ->
                            runCatching {
                                RuntimeBridge.nativeSessionWrite(id, Base64.encodeToString(action.bytes, Base64.NO_WRAP))
                            }
                        is TerminalAction.Resize ->
                            runCatching { RuntimeBridge.nativeSessionResize(id, action.rows, action.cols) }
                    }
                }
            }
            try {
                while (isActive) {
                    val result = withContext(Dispatchers.IO) {
                        runCatching { Json.terminalRead(RuntimeBridge.nativeSessionRead(id, 200)) }
                    }
                    val read = result.getOrElse { error ->
                        terminalBuffer.feed("\r\n[terminal error] ${error.message ?: "read failed"}\r\n")
                        _state.update {
                            it.copy(
                                terminalRunning = false,
                                terminalError = error.message ?: "Terminal read failed",
                                terminalOutput = terminalBuffer.snapshot(),
                            )
                        }
                        return@launch
                    }
                    if (read.data.isNotEmpty()) {
                        val (text, carry) = splitUtf8(terminalCarry, read.data)
                        terminalCarry = carry
                        if (text.isNotEmpty()) {
                            terminalBuffer.feed(text)
                            _state.update { it.copy(terminalOutput = terminalBuffer.snapshot()) }
                        }
                    }
                    if (read.eof) {
                        terminalBuffer.feed("\r\n[shell exited with code ${read.exitCode ?: "?"}]\r\n")
                        _state.update {
                            it.copy(
                                terminalRunning = false,
                                terminalExitCode = read.exitCode,
                                terminalOutput = terminalBuffer.snapshot(),
                            )
                        }
                        return@launch
                    }
                }
            } finally {
                channel.close()
                writer.cancel()
                terminalChannel = null
                withContext(NonCancellable + Dispatchers.IO) {
                    runCatching { RuntimeBridge.nativeSessionClose(id) }
                }
                if (activeSessionId == id) activeSessionId = 0L
            }
        }
    }

    /** Send text to the guest terminal. A trailing "\r" acts as Enter. */
    fun sendTerminalInput(text: String) {
        if (text.isEmpty()) return
        terminalChannel?.trySend(TerminalAction.Write(text.toByteArray(Charsets.UTF_8)))
    }

    /** Tell the guest terminal its new size (rows x columns). */
    fun terminalResize(rows: Int, cols: Int) {
        val r = rows.coerceIn(2, 500)
        val c = cols.coerceIn(10, 500)
        if (_state.value.terminalRows == r && _state.value.terminalCols == c) return
        _state.update { it.copy(terminalRows = r, terminalCols = c) }
        if (activeSessionId != 0L) {
            terminalChannel?.trySend(TerminalAction.Resize(r, c))
        }
    }

    /** Stop the running terminal session (kills the guest shell). */
    fun stopTerminal() {
        val id = activeSessionId
        if (id != 0L) {
            viewModelScope.launch(Dispatchers.IO) { runCatching { RuntimeBridge.nativeSessionStop(id) } }
        } else {
            terminalJob?.cancel()
            terminalJob = null
            terminalChannel?.close()
            terminalChannel = null
        }
    }

    override fun onCleared() {
        val sessionId = activeSessionId
        val opId = activeOperationId
        val app = getApplication<Application>()
        Thread {
            if (sessionId != 0L) runCatching { RuntimeBridge.nativeSessionClose(sessionId) }
            if (opId != 0L) {
                runCatching { RuntimeBridge.nativeOperationCancel(opId) }
            }
            runCatching { RuntimeWorkService.stop(app) }
        }.start()
        super.onCleared()
    }
}

/**
 * Split [chunk] (with bytes carried over from the previous chunk) into the
 * longest decodable UTF-8 prefix and the incomplete trailing bytes.
 */
private fun splitUtf8(carry: ByteArray, chunk: ByteArray): Pair<String, ByteArray> {
    val bytes = carry + chunk
    var cut = bytes.size
    var i = bytes.size - 1
    var checked = 0
    while (i >= 0 && checked < 4) {
        val b = bytes[i].toInt() and 0xFF
        if (b and 0xC0 == 0x80) {
            i--
            checked++
            continue
        }
        val need = when {
            b and 0xE0 == 0xC0 -> 2
            b and 0xF0 == 0xE0 -> 3
            b and 0xF8 == 0xF0 -> 4
            else -> 1
        }
        val have = bytes.size - i
        if (have < need) cut = i
        break
    }
    val text = String(bytes, 0, cut, Charsets.UTF_8)
    return text to bytes.copyOfRange(cut, bytes.size)
}
