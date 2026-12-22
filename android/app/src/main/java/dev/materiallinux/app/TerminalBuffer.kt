package dev.materiallinux.app

/**
 * A small line-oriented terminal renderer for the Console tab.
 *
 * The guest shell talks to a real pseudo-terminal and sends terminal control
 * sequences (cursor movement, erase line, colours). Compose `Text` cannot
 * interpret them, so this class keeps a simple character grid: it applies
 * carriage return, line feed, backspace, tab and the common CSI sequences, and
 * drops colour and mode sequences. It is not a complete terminal emulator.
 */
class TerminalBuffer {
    private val lines = ArrayList<StringBuilder>().apply { add(StringBuilder()) }
    private var row = 0
    private var col = 0
    private var state = State.Normal
    private val csi = StringBuilder()
    private val pending = StringBuilder()

    private enum class State { Normal, Esc, Csi, Osc, OscEsc, Charset }

    /** Feed decoded terminal text. Incomplete escape sequences are kept for the next call. */
    fun feed(text: String) {
        val input = pending.toString() + text
        pending.setLength(0)
        var i = 0
        while (i < input.length) {
            val c = input[i]
            when (state) {
                State.Normal -> when {
                    c == '\u001b' -> state = State.Esc
                    c == '\r' -> col = 0
                    c == '\n' -> newline()
                    c == '\b' -> if (col > 0) col--
                    c == '\t' -> col = (col / 8 + 1) * 8
                    c.code < 0x20 || c.code == 0x7f -> {}
                    else -> put(c)
                }
                State.Esc -> when (c) {
                    '[' -> {
                        csi.setLength(0)
                        state = State.Csi
                    }
                    ']' -> state = State.Osc
                    '(', ')' -> state = State.Charset
                    // Two-byte escapes such as ESC = / ESC >: ignore.
                    else -> state = State.Normal
                }
                State.Charset -> state = State.Normal
                State.Csi -> when {
                    c in '@'..'~' -> {
                        handleCsi(csi.toString(), c)
                        state = State.Normal
                    }
                    c == '\u001b' -> {
                        // Aborted sequence; start a new escape.
                        state = State.Esc
                    }
                    csi.length < 32 -> csi.append(c)
                    else -> state = State.Normal
                }
                State.Osc -> when {
                    c == '\u0007' -> state = State.Normal
                    c == '\u001b' -> state = State.OscEsc
                    else -> {}
                }
                State.OscEsc -> state = State.Normal
            }
            i++
        }
        // An escape sequence started at the very end of the chunk: keep it.
        if (state != State.Normal) {
            pending.append('\u001b')
            if (state == State.Csi) pending.append('[').append(csi)
        }
        state = State.Normal
        csi.setLength(0)
    }

    /** Current screen as plain text. */
    fun snapshot(): String {
        val text = lines.joinToString("\n") { it.toString().trimEnd() }
        return text.trimEnd('\n')
    }

    private fun put(c: Char) {
        val line = lineAt(row)
        while (line.length < col) line.append(' ')
        if (col < line.length) line.setCharAt(col, c) else line.append(c)
        col++
    }

    private fun newline() {
        if (row == lines.lastIndex) {
            lines.add(StringBuilder())
        }
        row++
        col = 0
        if (lines.size > MAX_LINES) {
            val drop = lines.size - MAX_LINES
            repeat(drop) { lines.removeAt(0) }
            row = (row - drop).coerceAtLeast(0)
        }
    }

    private fun lineAt(index: Int): StringBuilder {
        while (lines.size <= index) lines.add(StringBuilder())
        return lines[index]
    }

    private fun handleCsi(params: String, final: Char) {
        val numbers = params.split(';').map { it.toIntOrNull() ?: 0 }
        val first = numbers.firstOrNull() ?: 0
        when (final) {
            'K' -> {
                val line = lineAt(row)
                when (first) {
                    2 -> line.setLength(0)
                    0 -> if (col < line.length) line.setLength(col)
                    // 1: erase to start; rare in shells.
                }
            }
            'J' -> {
                when (first) {
                    2, 3 -> {
                        lines.clear()
                        lines.add(StringBuilder())
                        row = 0
                        col = 0
                    }
                    0 -> {
                        val line = lineAt(row)
                        if (col < line.length) line.setLength(col)
                    }
                }
            }
            'H', 'f' -> {
                row = ((numbers.getOrNull(0) ?: 1) - 1).coerceAtLeast(0)
                col = ((numbers.getOrNull(1) ?: 1) - 1).coerceAtLeast(0)
                lineAt(row)
            }
            'A' -> {
                row = (row - (first.takeIf { it > 0 } ?: 1)).coerceAtLeast(0)
                lineAt(row)
            }
            'B' -> {
                row += first.takeIf { it > 0 } ?: 1
                lineAt(row)
            }
            'C' -> col += first.takeIf { it > 0 } ?: 1
            'D' -> col = (col - (first.takeIf { it > 0 } ?: 1)).coerceAtLeast(0)
            'G' -> col = ((first.takeIf { it > 0 } ?: 1) - 1).coerceAtLeast(0)
            'd' -> {
                row = ((first.takeIf { it > 0 } ?: 1) - 1).coerceAtLeast(0)
                lineAt(row)
            }
            // Colours (m), cursor visibility (h/l), scroll regions (r) and
            // other display modes are ignored.
            else -> {}
        }
    }

    private companion object {
        const val MAX_LINES = 2000
    }
}
