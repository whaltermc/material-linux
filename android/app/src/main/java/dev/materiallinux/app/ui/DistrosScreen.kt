package dev.materiallinux.app.ui

import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Info
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.materiallinux.app.AppViewModel
import dev.materiallinux.app.DistroSpec
import dev.materiallinux.app.InstalledDistro
import dev.materiallinux.app.UpdatePlan

private val INSTANCE_NAME = Regex("^[A-Za-z0-9_][A-Za-z0-9_-]{0,39}$")

@Composable
fun DistrosScreen(
    state: AppViewModel.UiState,
    onInstall: (DistroSpec, String) -> Unit,
    onRemove: (String) -> Unit,
    onBackup: (String) -> Unit,
    onVerify: (String) -> Unit,
    onUpdate: (String) -> Unit,
    onDismissUpdate: () -> Unit,
    onRestoreFromUri: (Uri, String) -> Unit,
) {
    val info = state.info
    var pendingInstall by remember { mutableStateOf<DistroSpec?>(null) }
    var pendingRemove by remember { mutableStateOf<InstalledDistro?>(null) }
    var pendingRestore by remember { mutableStateOf(false) }
    val updatePlan = state.updatePlan

    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) pendingRestore = true
    }
    var pickedUri by remember { mutableStateOf<Uri?>(null) }

    LazyColumn(
        contentPadding = PaddingValues(horizontal = 20.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        item {
            ScreenHeader(
                title = "Distributions",
                subtitle = "Download an ARM64 root filesystem, verified with a pinned SHA-256 checksum.",
            )
        }

        if (info == null) {
            item { Text("Loading...", color = MaterialTheme.colorScheme.onSurfaceVariant) }
        } else {
            item {
                SectionTitle("Installed")
            }
            if (info.installed.isEmpty()) {
                item {
                    InfoCard(title = "No instances yet", icon = Icons.Filled.Info) {
                        Text(
                            "Pick a distribution below to create one. The download is stored in app-private storage and is removed after extraction.",
                            style = MaterialTheme.typography.bodyMedium,
                        )
                    }
                }
            } else {
                items(info.installed, key = { it.name }) { meta ->
                    InstalledCard(
                        meta = meta,
                        usage = state.storage?.instances?.firstOrNull { it.name == meta.name }?.rootfsBytes,
                        onBackup = { onBackup(meta.name) },
                        onVerify = { onVerify(meta.name) },
                        onUpdate = { onUpdate(meta.name) },
                        onRemove = { pendingRemove = meta },
                    )
                }
            }

            item {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    SectionTitle("Available")
                    TextButton(onClick = { picker.launch(arrayOf("application/gzip", "application/x-gzip", "application/octet-stream")) }) {
                        Text("Restore archive")
                    }
                }
            }
            items(info.catalog, key = { it.id }) { spec ->
                CatalogCard(spec = spec, enabled = state.busy == null) { pendingInstall = spec }
            }

            item {
                InfoCard(title = "How installs work", icon = Icons.Filled.Info) {
                    BulletLine("Archives are fetched over HTTPS only and must match the pinned SHA-256 and size in the runtime catalog.")
                    BulletLine("Extraction rejects paths that escape the instance folder and strips setuid/setgid/sticky bits.")
                    BulletLine("No install script from the archive runs. Installation only unpacks files.")
                    BulletLine("Each instance lives in its own folder. Backups keep a .sha256 file next to the archive.")
                }
            }
        }
    }

    pendingInstall?.let { spec ->
        InstallDialog(
            spec = spec,
            existingNames = info?.installed?.map { it.name } ?: emptyList(),
            onDismiss = { pendingInstall = null },
            onConfirm = { name ->
                pendingInstall = null
                onInstall(spec, name)
            },
        )
    }

    pendingRemove?.let { meta ->
        AlertDialog(
            onDismissRequest = { pendingRemove = null },
            title = { Text("Remove \"${meta.name}\"?") },
            text = {
                Text("This deletes the root filesystem of this instance. Backups in the backups folder are kept.")
            },
            confirmButton = {
                TextButton(onClick = {
                    pendingRemove = null
                    onRemove(meta.name)
                }) { Text("Remove") }
            },
            dismissButton = {
                TextButton(onClick = { pendingRemove = null }) { Text("Cancel") }
            },
        )
    }

    if (pendingRestore) {
        RestoreDialog(
            initialUri = pickedUri,
            existingNames = info?.installed?.map { it.name } ?: emptyList(),
            onDismiss = {
                pendingRestore = false
                pickedUri = null
            },
            onConfirm = { uri, name ->
                pendingRestore = false
                pickedUri = null
                onRestoreFromUri(uri, name)
            },
        )
    }

    updatePlan?.let { plan ->
        UpdatePlanDialog(plan = plan, onDismiss = onDismissUpdate)
    }
}

@Composable
private fun InstalledCard(
    meta: InstalledDistro,
    usage: Long?,
    onBackup: () -> Unit,
    onVerify: () -> Unit,
    onUpdate: () -> Unit,
    onRemove: () -> Unit,
) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh),
    ) {
        Column(modifier = Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(text = meta.name, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
                    Text(
                        text = "${meta.distroName} · ${meta.release}",
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                Text(
                    text = usage?.let { formatBytes(it) } ?: "",
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            MonoText("sha256 ${meta.archiveSha256.take(16)}… · ${meta.source}")
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                FilledTonalButton(onClick = onBackup, contentPadding = PaddingValues(horizontal = 14.dp)) { Text("Backup") }
                OutlinedButton(onClick = onVerify, contentPadding = PaddingValues(horizontal = 14.dp)) { Text("Verify") }
                OutlinedButton(onClick = onUpdate, contentPadding = PaddingValues(horizontal = 14.dp)) { Text("Update") }
                TextButton(onClick = onRemove) { Text("Remove", color = MaterialTheme.colorScheme.error) }
            }
        }
    }
}

@Composable
private fun CatalogCard(spec: DistroSpec, enabled: Boolean, onInstall: () -> Unit) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.large,
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
    ) {
        Column(modifier = Modifier.padding(18.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                Column(modifier = Modifier.weight(1f)) {
                    Text(text = spec.name, style = MaterialTheme.typography.titleLarge, fontWeight = FontWeight.SemiBold)
                    Text(
                        text = "${spec.release} · ${spec.architecture}",
                        style = MaterialTheme.typography.labelLarge,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
                Text(
                    text = formatBytes(spec.artifact.sizeBytes),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Text(
                text = spec.summary,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            MonoText("sha256 ${spec.artifact.sha256.take(24)}…")
            Button(onClick = onInstall, enabled = enabled) {
                Icon(Icons.Filled.Add, contentDescription = null)
                Text("  Install")
            }
        }
    }
}

@Composable
private fun InstallDialog(
    spec: DistroSpec,
    existingNames: List<String>,
    onDismiss: () -> Unit,
    onConfirm: (String) -> Unit,
) {
    var name by rememberSaveable(spec.id) { mutableStateOf(if (spec.id == "arch") "arch" else spec.id) }
    val trimmed = name.trim()
    val valid = INSTANCE_NAME.matches(trimmed)
    val duplicate = existingNames.contains(trimmed)
    val extra = spec.artifact.sizeBytes + (if (spec.id == "arch") 2_200_000_000L else 150_000_000L)

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Install ${spec.name}") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    "Download ${formatBytes(spec.artifact.sizeBytes)}, verify SHA-256, then extract. " +
                        "Needs about ${formatBytes(extra)} of free space in total.",
                    style = MaterialTheme.typography.bodyMedium,
                )
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("Instance name") },
                    singleLine = true,
                    isError = trimmed.isNotEmpty() && (!valid || duplicate),
                    supportingText = {
                        when {
                            !valid && trimmed.isNotEmpty() -> Text("Use 1-40 letters, digits, '-' or '_'.")
                            duplicate -> Text("An instance with this name already exists.")
                            else -> Text("Lower-case letters, digits, '-' and '_'.")
                        }
                    },
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onConfirm(trimmed) }, enabled = valid && !duplicate) { Text("Install") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    )
}

@Composable
private fun RestoreDialog(
    initialUri: Uri?,
    existingNames: List<String>,
    onDismiss: () -> Unit,
    onConfirm: (Uri, String) -> Unit,
) {
    var uri by remember { mutableStateOf(initialUri) }
    var name by rememberSaveable { mutableStateOf("restored") }
    val picker = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { picked ->
        if (picked != null) uri = picked
    }
    val trimmed = name.trim()
    val valid = INSTANCE_NAME.matches(trimmed) && !existingNames.contains(trimmed)

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Restore archive") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text(
                    "Choose a .tar.gz backup or rootfs archive from your device. It is extracted into a new instance. A checksum is checked when a .sha256 file sits next to the archive inside the app; for picked files only the archive structure is checked.",
                    style = MaterialTheme.typography.bodyMedium,
                )
                OutlinedButton(onClick = {
                    picker.launch(arrayOf("application/gzip", "application/x-gzip", "application/octet-stream"))
                }) {
                    Text(if (uri == null) "Choose file" else "File chosen — change")
                }
                OutlinedTextField(
                    value = name,
                    onValueChange = { name = it },
                    label = { Text("New instance name") },
                    singleLine = true,
                    isError = trimmed.isNotEmpty() && !valid,
                )
            }
        },
        confirmButton = {
            TextButton(
                onClick = { uri?.let { onConfirm(it, trimmed) } },
                enabled = uri != null && valid,
            ) { Text("Restore") }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text("Cancel") }
        },
    )
}

@Composable
private fun UpdatePlanDialog(plan: UpdatePlan, onDismiss: () -> Unit) {
    // The plan dialog is dismissed through the ViewModel to clear state.
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Update command") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                Text("Run this command in the Console tab when you want to update packages:", style = MaterialTheme.typography.bodyMedium)
                Card(colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHighest)) {
                    MonoText(
                        text = plan.command.joinToString(" "),
                        modifier = Modifier.padding(12.dp),
                    )
                }
                Text(plan.note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text("Close") }
        },
    )
}
