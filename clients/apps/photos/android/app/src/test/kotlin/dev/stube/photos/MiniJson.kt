package dev.stube.photos

/**
 * Just enough JSON for the contract fixture, so that the JVM tests need no dependency: objects
 * become maps, arrays lists, integers [Long]s, and `null`, booleans and strings are themselves.
 * [render] writes any such value in one canonical form (sorted keys, integers as integers), so two
 * values can be compared as text whichever number type a map carries.
 */
object MiniJson {
    fun parse(text: String): Any? {
        val p = Parser(text)
        val value = p.value()
        p.skip()
        require(p.done()) { "trailing text at ${p.at}" }
        return value
    }

    fun render(value: Any?): String = StringBuilder().also { write(it, value) }.toString()

    private fun write(out: StringBuilder, value: Any?) {
        when (value) {
            null -> out.append("null")
            is Boolean -> out.append(value)
            is Number -> out.append(value.toLong())
            is String -> quote(out, value)
            is Map<*, *> -> {
                out.append('{')
                value.entries.map { it.key.toString() to it.value }.sortedBy { it.first }.forEachIndexed { i, (k, v) ->
                    if (i > 0) out.append(',')
                    quote(out, k)
                    out.append(':')
                    write(out, v)
                }
                out.append('}')
            }
            is List<*> -> {
                out.append('[')
                value.forEachIndexed { i, v ->
                    if (i > 0) out.append(',')
                    write(out, v)
                }
                out.append(']')
            }
            else -> throw IllegalArgumentException("not a JSON value: ${value::class}")
        }
    }

    private fun quote(out: StringBuilder, s: String) {
        out.append('"')
        for (c in s) {
            when (c) {
                '"' -> out.append("\\\"")
                '\\' -> out.append("\\\\")
                '\n' -> out.append("\\n")
                else -> out.append(c)
            }
        }
        out.append('"')
    }

    private class Parser(private val s: String) {
        var at = 0

        fun done() = at >= s.length

        fun skip() {
            while (at < s.length && s[at].isWhitespace()) at++
        }

        fun value(): Any? {
            skip()
            return when (val c = s[at]) {
                '{' -> obj()
                '[' -> arr()
                '"' -> str()
                't' -> lit("true", true)
                'f' -> lit("false", false)
                'n' -> lit("null", null)
                else -> if (c == '-' || c.isDigit()) num() else throw IllegalArgumentException("unexpected '$c' at $at")
            }
        }

        private fun lit(word: String, v: Any?): Any? {
            require(s.startsWith(word, at)) { "expected $word at $at" }
            at += word.length
            return v
        }

        private fun num(): Long {
            val start = at
            if (s[at] == '-') at++
            while (at < s.length && s[at].isDigit()) at++
            return s.substring(start, at).toLong()
        }

        private fun str(): String {
            at++
            val out = StringBuilder()
            while (s[at] != '"') {
                val c = s[at++]
                if (c != '\\') {
                    out.append(c)
                    continue
                }
                when (val e = s[at++]) {
                    '"', '\\', '/' -> out.append(e)
                    'n' -> out.append('\n')
                    't' -> out.append('\t')
                    'u' -> {
                        out.append(s.substring(at, at + 4).toInt(16).toChar())
                        at += 4
                    }
                    else -> throw IllegalArgumentException("bad escape \\$e at $at")
                }
            }
            at++
            return out.toString()
        }

        private fun arr(): List<Any?> {
            at++
            val out = ArrayList<Any?>()
            skip()
            if (s[at] == ']') {
                at++
                return out
            }
            while (true) {
                out += value()
                skip()
                if (s[at++] == ']') return out
            }
        }

        private fun obj(): Map<String, Any?> {
            at++
            val out = LinkedHashMap<String, Any?>()
            skip()
            if (s[at] == '}') {
                at++
                return out
            }
            while (true) {
                skip()
                val key = str()
                skip()
                require(s[at++] == ':') { "expected : at $at" }
                out[key] = value()
                skip()
                if (s[at++] == '}') return out
            }
        }
    }
}
