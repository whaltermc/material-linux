package dev.materiallinux.app.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.PlayArrow
import androidx.compose.material3.AssistChip
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.materiallinux.app.AppViewModel

private val QUICK_COMMANDS = listOf(
    "cat /etc/os-release",
    "uname -a",
    "id",
    "ls /",
    "cat /etc/resolv.conf",
)

@Composable
fun ConsoleScreen(
    state: AppViewModel.UiState,
    onSelectInstance: (String) -> Unit,
    onRun: (String) -> Unit,
) {
    val instances = state.info?.installed?.map { it.name } ?: emptyList()
    val selected = state.consoleInstance
    var command by rememberSaveable { mutableStateOf("cat /etc/os-release") }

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
            subtitle = "Run one command inside an installed instance through PRoot. No root access is used.",
        )

        if (state.info == null) {
            Text("Loading...", color = MaterialTheme.colorScheme.onSurfaceVariant)
        } else if (instances.isEmpty()) {
            InfoCard(title = "No instance to run", icon = Icons.Filled.PlayArrow) {
                Text(
                    "Install a distribution from the Distros tab first. Then you can run commands such as cat /etc/os-release inside it.",
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        } else {
            SectionTitle("Instance")
            InstanceChips(instances = instances, selected = selected, onSelect = onSelectInstance)

            OutlinedTextField(
                value = command,
                onValueChange = { command = it },
                modifier = Modifier.fillMaxWidth(),
                label = { Text("Command") },
                placeholder = { Text("cat /etc/os-release") },
                singleLine = true,
            )

            Row(
                modifier = Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                QUICK_COMMANDS.forEach { quick ->
                    AssistChip(onClick = { command = quick }, label = { Text(quick) })
                }
            }

            Button(
                onClick = { onRun(command) },
                enabled = selected != null && command.isNotBlank() && !state.consoleRunning,
            ) {
                Icon(Icons.Filled.PlayArrow, contentDescription = null)
                Text("  Run")
            }

            if (state.consoleRunning) {
                LinearProgressIndicator(modifier = Modifier.fillMaxWidth())
            }

            Card(
                modifier = Modifier.fillMaxWidth(),
                shape = MaterialTheme.shapes.large,
                colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHighest),
            ) {
                Column(modifier = Modifier.padding(16.dp)) {
                    if (state.consoleOutput.isEmpty()) {
                        Text(
                            "Output appears here.",
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    } else {
                        MonoText(
                            text = state.consoleOutput,
                            modifier = Modifier.fillMaxWidth().heightIn(min = 120.dp),
                        )
                    }
                }
            }

            Text(
                "Each run starts /bin/sh -c inside the guest with a clean environment and a 30 second timeout. " +
                    "This is a rootless userspace session, not a virtual machine and not a full Linux boot.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
