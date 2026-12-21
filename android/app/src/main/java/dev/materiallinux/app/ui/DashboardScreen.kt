package dev.materiallinux.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.materiallinux.app.AppViewModel

@Composable
fun DashboardScreen(
    state: AppViewModel.UiState,
    onRefresh: () -> Unit,
    onOpenDistros: () -> Unit,
) {
    val info = state.info
    val storage = state.storage

    LazyColumn(
        contentPadding = PaddingValues(horizontal = 20.dp, vertical = 20.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        item {
            ScreenHeader(
                title = "Material Linux",
                subtitle = "A native ARM64 Linux userspace on your Android kernel. No virtual machine.",
            )
        }

        if (state.loading && info == null) {
            item {
                Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.Center) {
                    CircularProgressIndicator()
                }
            }
        }

        if (info != null) {
            item {
                InfoCard(
                    title = "Runtime",
                    icon = Icons.Filled.Home,
                    container = MaterialTheme.colorScheme.primaryContainer,
                ) {
                    StatRow("Runtime version", info.runtimeVersion)
                    StatRow("Runtime CPU", info.targetArch)
                    StatRow("Rootless backend (PRoot)", if (info.prootAvailable) "Available" else "Missing", emphasize = true)
                    StatRow("Root backend (chroot)", if (info.chrootAvailable) "Available" else "Not available")
                    StatRow("ARM64 root filesystems", if (info.archSupported) "Supported" else "Not supported on this CPU")
                    StatRow("Installed instances", info.installed.size.toString())
                    StatRow("Free storage", info.freeBytes?.let { formatBytes(it) } ?: "unknown")
                }
            }

            if (!info.prootAvailable) {
                item {
                    WarningCard(
                        "PRoot files are missing",
                        "The rootless backend needs the PRoot files in the app's native library folder. Run scripts/fetch-android-runtime-deps.sh, then rebuild the app.",
                    )
                }
            }
            if (!info.archSupported) {
                item {
                    WarningCard(
                        "This runtime is not built for ARM64",
                        "The catalog contains ARM64 root filesystems. They only run on an ARM64 device. This build can still manage files, but it cannot run Linux commands from those root filesystems.",
                    )
                }
            }
            if (info.installed.isEmpty()) {
                item {
                    InfoCard(title = "Start here", icon = Icons.Filled.Info) {
                        Text(
                            "Install Arch Linux ARM, Debian or Ubuntu Base from the Distros tab. The runtime downloads the archive over HTTPS, checks its SHA-256 and extracts it into app-private storage.",
                            style = MaterialTheme.typography.bodyMedium,
                        )
                        Button(onClick = onOpenDistros) { Text("Open Distros") }
                    }
                }
            }
        }

        if (storage != null) {
            item {
                InfoCard(title = "Storage", icon = Icons.Filled.Info) {
                    StatRow("Root filesystems", formatBytes(storage.rootfsBytes))
                    StatRow("Backups", formatBytes(storage.backupsBytes))
                    StatRow("Download cache", formatBytes(storage.cacheBytes))
                    StatRow("Free on device", storage.freeBytes?.let { formatBytes(it) } ?: "unknown")
                }
            }
        }

        item {
            InfoCard(title = "Working today", icon = Icons.Filled.Home) {
                BulletLine("Install and verify Arch Linux ARM, Debian and Ubuntu ARM64 root filesystems", true)
                BulletLine("Run commands inside an instance through PRoot, without root", true)
                BulletLine("Create, restore and remove instances; back up and check them", true)
                BulletLine("Use wallpaper colors on Android 12+ (Material You)", true)
            }
        }

        item {
            InfoCard(title = "Not built yet", icon = Icons.Filled.Warning) {
                BulletLine("GPU-accelerated Wayland desktop compositor and Android display bridge (Milestones 3 and 4)", false)
                BulletLine("Hyprland desktop session", false)
                BulletLine("Touch, keyboard, mouse, audio and external display bridge (Milestone 5)", false)
                BulletLine("An interactive terminal with a pseudo-terminal. The Console tab runs single commands and shows their output.", false)
            }
        }

        item {
            Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.End) {
                Button(onClick = onRefresh) {
                    Icon(Icons.Filled.Refresh, contentDescription = null)
                    Text("  Refresh")
                }
            }
        }
    }
}

@Composable
private fun WarningCard(title: String, body: String) {
    Card(
        modifier = Modifier.fillMaxWidth(),
        colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.errorContainer),
        shape = MaterialTheme.shapes.large,
    ) {
        androidx.compose.foundation.layout.Column(
            modifier = Modifier.padding(18.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                Icon(
                    Icons.Filled.Warning,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.onErrorContainer,
                )
                Text(
                    text = title,
                    style = MaterialTheme.typography.titleMedium,
                    color = MaterialTheme.colorScheme.onErrorContainer,
                )
            }
            Text(
                text = body,
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onErrorContainer,
            )
        }
    }
}
