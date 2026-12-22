package dev.materiallinux.app

/**
 * JNI bridge to the Rust runtime (`libmaterial_linux_rt.so`).
 *
 * Every function blocks and must be called from a background thread. All
 * functions return JSON strings. Rust throws `RuntimeException` on failure.
 */
object RuntimeBridge {
    init {
        System.loadLibrary("material_linux_rt")
    }

    external fun nativeInfo(dataRoot: String, nativeLibDir: String): String
    external fun nativeInstall(dataRoot: String, distroId: String, instance: String, operationId: Long): String
    external fun nativeRestore(
        dataRoot: String,
        archivePath: String,
        instance: String,
        sha256OrEmpty: String,
        operationId: Long,
    ): String
    external fun nativeList(dataRoot: String): String
    external fun nativeRemove(dataRoot: String, instance: String): String
    external fun nativeStorage(dataRoot: String): String
    external fun nativeBackup(dataRoot: String, instance: String, operationId: Long): String
    external fun nativeVerify(dataRoot: String, instance: String): String
    external fun nativeUpdatePlan(dataRoot: String, instance: String): String
    external fun nativeRunCommand(
        dataRoot: String,
        nativeLibDir: String,
        instance: String,
        command: String,
        timeoutMs: Long,
    ): String
    external fun nativeDesktopReadiness(
        dataRoot: String,
        instance: String,
        waylandBridge: Boolean,
        gpuVerified: Boolean,
    ): String
    external fun nativeGpuDecision(capsJson: String): String
    external fun nativeAudioPlan(capsJson: String): String

    // Progress and cancellation for long operations.
    external fun nativeOperationCreate(): Long
    external fun nativeOperationStatus(operationId: Long): String
    external fun nativeOperationCancel(operationId: Long): String
    external fun nativeOperationRelease(operationId: Long): String

    // Interactive PTY terminal sessions.
    external fun nativeSessionStart(
        dataRoot: String,
        nativeLibDir: String,
        instance: String,
        rows: Int,
        cols: Int,
    ): String
    external fun nativeSessionRead(sessionId: Long, timeoutMs: Long): String
    external fun nativeSessionWrite(sessionId: Long, dataBase64: String): String
    external fun nativeSessionResize(sessionId: Long, rows: Int, cols: Int): String
    external fun nativeSessionStop(sessionId: Long): String
    external fun nativeSessionClose(sessionId: Long): String
}
