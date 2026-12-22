package dev.materiallinux.app.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material.icons.filled.Send
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.unit.dp
import dev.materiallinux.app.AppViewModel

private val SPECIAL_KEYS = listOf(
    "Ctrl+C" to "\u0003",
    "Ctrl+D" to "\u0004",
    "Tab" to "\t",
    "Esc" to "\u001B",
    "↑" to "\u001B[A",
    "↓" to "\u001B[B",
    "Ctrl+L" to "\u000C",
)

@Composable
fun ConsoleScreen(
    state: AppViewModel.UiState,
    onSelectInstance: (String) -> Unit,
    onStart: () -> Unit,
    onStop: () -> Unit,
    onInput: (String) -> Unit,
    onResize: (Int, Int) -> Unit,
) {
    val instances = state.info?.installed?.map { it.name } ?: emptyList()
    val selected = state.consoleInstance
    var input by rememberSaveable { mutableStateOf("") }
    val scrollState = rememberScrollState()
    val density = LocalDensity.current

    LaunchedEffect(state.terminalOutput) {
        scrollState.scrollTo(scrollState.maxValue)
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .imePadding()
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        ScreenHeader(
            title = "Console",
            subtitle = "Interactive terminal (PTY) inside an installed instance through PRoot. This is a rootless Linux userspace session, not a virtual machine.",
        )

        if (state.info == null) {
            Text("Loading...", color = MaterialTheme.colorScheme.onSurfaceVariant)
        } else if (instances.isEmpty()) {
            InfoCard(title = "No instance to run", icon = Icons.Filled.PlayArrow) {
                Text(
                    "Install a distribution from the Distros tab first. Then you can open a shell inside it here.",
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        } else {
            SectionTitle("Instance")
            InstanceChips(instances = instances, selected = selected, onSelect = onSelectInstance)

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(10.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                if (state.terminalRunning) {
                    FilledTonalButton(onClick = onStop) {
                        Icon(Icons.Filled.Close, contentDescription = null)
                        Text("  Stop")
                    }
                } else {
                    Button(onClick = onStart, enabled = selected != null) {
                        Icon(Icons.Filled.PlayArrow, contentDescription = null)
                        Text("  Start terminal")
                    }
                }
                val status = when {
                    state.terminalRunning -> "Running in ${state.terminalInstance ?: selected}"
                    state.terminalExitCode != null -> "Shell exited with code ${state.terminalExitCode}"
                    state.terminalError != null -> "Terminal error"
                    else -> ""
                }
                if (status.isNotEmpty()) {
                    Text(
                        text = status,
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }

            state.terminalError?.let { error ->
                Text(
                    text = error,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }

            Card(
                modifier = Modifier.fillMaxWidth(),
                shape = MaterialTheme.shapes.large,
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHighest),
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(320.dp)
                        .onSizeChanged { size ->
                            val cols = ((size.width / density.density) / 7.2f).toInt().coerceIn(20, 300)
                            val rows = ((size.height / density.density) / 15f).toInt().coerceIn(4, 120)
                            onResize(rows, cols)
                        }
                        .padding(12.dp),
                ) {
                    Column(modifier = Modifier.fillMaxSize().verticalScroll(scrollState)) {
                        MonoText(
                            text = state.terminalOutput.ifEmpty {
                                "Start the terminal, then type a command below and press Enter.\nThe guest shell runs inside the instance through PRoot."
                            },
                        )
                    }
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                OutlinedTextField(
                    value = input,
                    onValueChange = { input = it },
                    modifier = Modifier.weight(1f),
                    label = { Text("Input") },
                    placeholder = { Text("ls -l /") },
                    singleLine = true,
                    enabled = state.terminalRunning,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = {
                        if (state.terminalRunning && input.isNotEmpty()) {
                            onInput(input + "\r")
                            input = ""
                        }
                    }),
                )
                FilledIconButton(
                    onClick = {
                        if (input.isNotEmpty()) {
                            onInput(input + "\r")
                            input = ""
                        }
                    },
                    enabled = state.terminalRunning && input.isNotEmpty(),
                ) {
                    Icon(Icons.Filled.Send, contentDescription = "Send")
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                SPECIAL_KEYS.forEach { (label, sequence) ->
                    AssistChip(
                        onClick = { onInput(sequence) },
                        enabled = state.terminalRunning,
                        label = { Text(label) },
                    )
                }
            }

            Text(
                "The shell runs on a real pseudo-terminal, so jobs, Ctrl+C, prompts and colours work. " +
                    "Each session is a rootless userspace process tree through PRoot, not a virtual machine and not a full Linux boot.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
