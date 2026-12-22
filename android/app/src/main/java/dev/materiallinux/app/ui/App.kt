package dev.materiallinux.app.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.List
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import dev.materiallinux.app.AppViewModel

@Composable
fun MaterialLinuxApp(viewModel: AppViewModel = viewModel()) {
    val state by viewModel.state.collectAsStateWithLifecycle()
    var tab by rememberSaveable { mutableIntStateOf(0) }
    val snackbarHostState = remember { SnackbarHostState() }

    LaunchedEffect(state.message) {
        val message = state.message
        if (message != null) {
            snackbarHostState.showSnackbar(message)
            viewModel.clearMessage()
        }
    }

    Scaffold(
        snackbarHost = { SnackbarHost(snackbarHostState) },
        bottomBar = {
            NavigationBar {
                NavigationBarItem(
                    selected = tab == 0,
                    onClick = { tab = 0 },
                    icon = { Icon(Icons.Filled.Home, contentDescription = null) },
                    label = { Text("Home") },
                )
                NavigationBarItem(
                    selected = tab == 1,
                    onClick = { tab = 1 },
                    icon = { Icon(Icons.Filled.List, contentDescription = null) },
                    label = { Text("Distros") },
                )
                NavigationBarItem(
                    selected = tab == 2,
                    onClick = { tab = 2 },
                    icon = { Icon(Icons.Filled.PlayArrow, contentDescription = null) },
                    label = { Text("Console") },
                )
                NavigationBarItem(
                    selected = tab == 3,
                    onClick = { tab = 3 },
                    icon = { Icon(Icons.Filled.Settings, contentDescription = null) },
                    label = { Text("Desktop") },
                )
            }
        },
    ) { padding ->
        Box(modifier = Modifier.fillMaxSize().padding(padding)) {
            when (tab) {
                0 -> DashboardScreen(
                    state = state,
                    onRefresh = viewModel::refresh,
                    onOpenDistros = { tab = 1 },
                )
                1 -> DistrosScreen(
                    state = state,
                    onInstall = viewModel::install,
                    onRemove = viewModel::remove,
                    onBackup = viewModel::backup,
                    onVerify = viewModel::verify,
                    onUpdate = viewModel::showUpdatePlan,
                    onDismissUpdate = viewModel::dismissUpdatePlan,
                    onRestoreFromUri = viewModel::restoreFromUri,
                )
                2 -> ConsoleScreen(
                    state = state,
                    onSelectInstance = viewModel::selectConsoleInstance,
                    onStart = viewModel::startTerminal,
                    onStop = viewModel::stopTerminal,
                    onInput = viewModel::sendTerminalInput,
                    onResize = viewModel::terminalResize,
                )
                else -> DesktopScreen(
                    state = state,
                    onSelectInstance = viewModel::selectConsoleInstance,
                    onCheck = viewModel::loadReadiness,
                )
            }

            val busy = state.busy
            if (busy != null) {
                BusyOverlay(
                    text = busy,
                    cancellable = state.busyCancellable,
                    operation = state.operation,
                    onCancel = viewModel::cancelOperation,
                )
            }
        }
    }
}

@Composable
private fun BusyOverlay(
    text: String,
    cancellable: Boolean,
    operation: dev.materiallinux.app.OperationStatus?,
    onCancel: () -> Unit,
) {
    Box(
        modifier = Modifier.fillMaxSize().background(Color.Black.copy(alpha = 0.45f)),
        contentAlignment = Alignment.Center,
    ) {
        Surface(
            shape = MaterialTheme.shapes.large,
            color = MaterialTheme.colorScheme.surfaceContainerHighest,
            tonalElevation = 6.dp,
            shadowElevation = 8.dp,
            modifier = Modifier.padding(32.dp),
        ) {
            Column(
                modifier = Modifier.padding(24.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(16.dp),
            ) {
                val fraction = operation?.fraction
                if (fraction != null) {
                    LinearProgressIndicator(
                        progress = { fraction.coerceIn(0f, 1f) },
                        modifier = Modifier.fillMaxWidth(),
                    )
                } else {
                    LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
                }
                Text(
                    text = text,
                    style = MaterialTheme.typography.bodyMedium,
                    fontWeight = FontWeight.Medium,
                    textAlign = TextAlign.Center,
                )
                operation?.let { op ->
                    val detail = buildString {
                        append(stageLabel(op.stage))
                        val total = op.total
                        if (total != null && total > 0) {
                            append(" · ").append(formatBytes(op.done)).append(" / ").append(formatBytes(total))
                        } else if (op.done > 0) {
                            append(" · ").append(formatBytes(op.done))
                        }
                        if (op.message.isNotEmpty()) append(" · ").append(op.message)
                    }
                    Text(
                        text = detail,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                }
                if (cancellable) {
                    Text(
                        text = if (operation?.cancelled == true) {
                            "Cancelling and cleaning up partial files..."
                        } else {
                            "Runs in the background. Pull down the notification shade to see progress, or switch apps while it works."
                        },
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                    Button(onClick = onCancel, enabled = operation?.cancelled != true) {
                        Text("Cancel")
                    }
                } else {
                    Text(
                        text = "Keep the app open while this runs.",
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                }
            }
        }
    }
}

private fun stageLabel(stage: String): String = when (stage) {
    "resolve" -> "Resolving"
    "download" -> "Downloading"
    "verify" -> "Verifying"
    "extract" -> "Extracting"
    "backup" -> "Backing up"
    "restore" -> "Restoring"
    "remove" -> "Removing"
    "starting" -> "Starting"
    else -> stage.replaceFirstChar { it.uppercase() }
}
