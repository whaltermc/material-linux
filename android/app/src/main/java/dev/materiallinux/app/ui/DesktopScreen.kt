package dev.materiallinux.app.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dev.materiallinux.app.AppViewModel
import dev.materiallinux.app.DesktopReadiness
import dev.materiallinux.app.RenderDecision
import dev.materiallinux.app.AudioPlan

private fun renderPathLabel(path: String): String = when (path) {
    "vulkan_external_memory" -> "Vulkan with external memory (target)"
    "gles_egl_external_texture" -> "OpenGL ES / EGL on Android surface (target)"
    "software_fallback" -> "Software rendering (fallback)"
    else -> path
}

@Composable
fun DesktopScreen(
    state: AppViewModel.UiState,
    onSelectInstance: (String) -> Unit,
    onCheck: (String) -> Unit,
) {
    val instances = state.info?.installed?.map { it.name } ?: emptyList()
    val selected = state.consoleInstance

    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .imePadding()
            .padding(20.dp),
        verticalArrangement = Arrangement.spacedBy(14.dp),
    ) {
        ScreenHeader(
            title = "Desktop & device",
            subtitle = "What this device and your root filesystem can do today. The runtime reports limits instead of hiding them.",
        )

        state.gpuDecision?.let { decision ->
            GraphicsCard(decision)
        }

        state.audioPlan?.let { plan ->
            AudioCard(plan)
        }

        InfoCard(title = "Desktop session", icon = Icons.Filled.Settings) {
            Text(
                "The desktop compositor is not implemented yet. Milestones 4 and 5 cover an accelerated Wayland path and a Material You desktop shell. " +
                    "This panel only inspects what is installed inside an instance.",
                style = MaterialTheme.typography.bodyMedium,
            )
        }

        if (instances.isEmpty()) {
            InfoCard(title = "Readiness", icon = Icons.Filled.Info) {
                Text(
                    "Install a distribution first. The runtime can then check whether a Wayland compositor such as Hyprland is present in its root filesystem.",
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        } else {
            SectionTitle("Check an instance")
            InstanceChips(
                instances = instances,
                selected = state.readinessInstance ?: selected,
                onSelect = { onCheck(it) },
            )
            val readiness = state.readiness
            if (readiness != null && state.readinessInstance == (state.readinessInstance ?: selected)) {
                ReadinessCard(readiness)
            }
        }

        InfoCard(title = "Roadmap status", icon = Icons.Filled.Warning) {
            BulletLine("Milestone 1 — runtime foundation: PRoot process backend, filesystem layout, verified downloads", true)
            BulletLine("Milestone 2 — distribution manager: Arch Linux ARM, Debian, Ubuntu install, backup, restore, remove", true)
            BulletLine("Milestone 3 — interactive sessions: PTY terminal, progress and cancel, foreground service", true)
            BulletLine("Milestone 4 — desktop graphics: Wayland compositor and accelerated Android display bridge", false)
            BulletLine("Milestone 5 — desktop experience: Material You desktop shell", false)
            BulletLine("Milestone 6 — Android integration: touch, keyboard, mouse, audio, storage, external display", false)
            BulletLine("Milestone 7 — optimization: startup, memory, GPU and input latency profiling", false)
        }
    }
}

@Composable
private fun GraphicsCard(decision: RenderDecision) {
    InfoCard(title = "Graphics policy", icon = Icons.Filled.Settings) {
        StatRow("Target render path", renderPathLabel(decision.path), emphasize = true)
        StatRow("Uses the GPU", if (decision.accelerated) "Yes (target)" else "No")
        StatRow("Compositor implemented", if (decision.compositorImplemented) "Yes" else "No")
        decision.reasons.forEach { reason ->
            BulletLine(reason)
        }
        if (!decision.compositorImplemented) {
            Text(
                "This is the path the runtime would use. No compositor consumes it yet, and the app does not provide a Wayland host bridge, so the policy cannot claim a working accelerated desktop.",
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun AudioCard(plan: AudioPlan) {
    InfoCard(title = "Audio plan", icon = Icons.Filled.Settings) {
        StatRow("Host output", plan.hostOutput, emphasize = true)
        StatRow("Guest bridge", plan.bridge)
        StatRow("Sample rate", "${plan.sampleRateHz} Hz")
        StatRow("Frames per burst", plan.framesPerBurst.toString())
        StatRow("Low latency reported", if (plan.lowLatency) "Yes" else "No")
        StatRow("Bridge implemented", if (plan.bridgeImplemented) "Yes" else "No")
        Text(
            plan.note,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

@Composable
private fun ReadinessCard(readiness: DesktopReadiness) {
    InfoCard(title = "Readiness report", icon = Icons.Filled.Info) {
        StatRow("Hyprland binary found", if (readiness.hyprlandBinary) "Yes" else "No")
        StatRow("Wayland sessions", if (readiness.waylandSessions.isEmpty()) "none" else readiness.waylandSessions.joinToString(", "))
        StatRow("Compositor binaries", if (readiness.waylandCompositors.isEmpty()) "none" else readiness.waylandCompositors.joinToString(", "))
        StatRow("Xwayland found", if (readiness.xwaylandBinary) "Yes" else "No")
        StatRow("dbus-launch found", if (readiness.dbusLaunchBinary) "Yes" else "No")
        StatRow("Can start desktop now", if (readiness.canStartDesktop) "Yes" else "No", emphasize = true)
        Text(
            readiness.assessment,
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}
