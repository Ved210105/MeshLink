package dev.meshlink.notif

/**
 * Context-aware OTP / verification-code extractor for mirrored notifications.
 * Runs in `:svc` (pure Kotlin, zero Android UI dependencies) and never logs inputs or codes.
 */
object OtpExtractor {

    private val KEYWORD_REGEX = Regex(
        """\b(?:otp|code|verif\w*|pin|passcode|log\s*-?in|sign\s*-?in|2fa|mfa|one[\s-]time|security|auth\w*|confirm\w*)\b""",
        RegexOption.IGNORE_CASE,
    )

    private val URL_REGEX = Regex("""https?://\S+""", RegexOption.IGNORE_CASE)
    private val ISO_DATE_REGEX = Regex("""\b\d{4}[-/.]\d{1,2}[-/.]\d{1,2}\b""")
    private val DMY_DATE_REGEX = Regex("""\b\d{1,2}[-/.]\d{1,2}[-/.]\d{2,4}\b""")
    private val TIME_REGEX = Regex("""\b\d{1,2}:\d{2}(?::\d{2})?\b""")

    private val PREFIX_CURRENCY_REGEX = Regex(
        """(?:[\$€£₹¥₩]|(?i:\b(?:rs(?:\.|\b)|(?:inr|usd|eur|gbp|cad|aud|jpy|aed)\b)))\s*\d[\d,]*(?:\.\d+)?"""
    )
    private val SUFFIX_CURRENCY_REGEX = Regex(
        """\b\d[\d,]*(?:\.\d+)?\s*(?i:(?:rs(?:\.|\b)|(?:inr|usd|eur|gbp|dollars?|rupees?)\b))"""
    )
    private val DECIMAL_REGEX = Regex("""\b\d+\.\d+\b""")

    /** Matches digit groups separated only by spaces/hyphens/parens/dots (single line) to reject 10+ digit phone numbers. */
    private val PHONE_CANDIDATE_REGEX = Regex(
        """\+?(?:\(\d{2,4}\)|\d+)(?:[ \t\-]+|\.(?=\d)|[ \t]*\(\d{2,4}\)[ \t]*|\d)*"""
    )

    /**
     * Matches:
     * 1. Letter-prefixed codes like `G-123456`
     * 2. Hyphen-split codes like `123-456` or `12-34-56`
     * 3. Plain 4–8 digit codes like `482910`
     */
    private val CODE_CANDIDATE_REGEX = Regex(
        """(?<![A-Za-z0-9])(?:[A-Za-z]-(\d{4,8})|(\d{2,4}(?:-\d{2,4}){1,2})|(\d{4,8}))(?![A-Za-z0-9])"""
    )

    /**
     * Extracts a 4–8 digit numeric OTP from a notification's [title] and [text], or `null` if no
     * plausible OTP is found in a verification/auth context.
     */
    fun extract(title: String, text: String): String? {
        val combined = "$title\n$text"
        if (!KEYWORD_REGEX.containsMatchIn(combined)) return null

        // Scan body first so SMS sender shortcodes in the title (e.g. "32665") never shadow the real OTP.
        return extractFromSegment(text) ?: extractFromSegment(title)
    }

    private fun extractFromSegment(raw: String): String? {
        if (raw.isBlank()) return null
        val sanitized = sanitize(raw)
        for (match in CODE_CANDIDATE_REGEX.findAll(sanitized)) {
            val token = match.groups[1]?.value
                ?: match.groups[2]?.value
                ?: match.groups[3]?.value
                ?: continue
            val digits = token.replace("-", "")
            if (digits.length !in 4..8) continue
            if (isLikelyYear(digits)) continue
            return digits
        }
        return null
    }

    private fun sanitize(input: String): String {
        var s = URL_REGEX.replace(input, " ")
        s = ISO_DATE_REGEX.replace(s, " ")
        s = DMY_DATE_REGEX.replace(s, " ")
        s = TIME_REGEX.replace(s, " ")
        s = PREFIX_CURRENCY_REGEX.replace(s, " ")
        s = SUFFIX_CURRENCY_REGEX.replace(s, " ")
        s = DECIMAL_REGEX.replace(s, " ")
        s = PHONE_CANDIDATE_REGEX.replace(s) { m ->
            val digitCount = m.value.count { it.isDigit() }
            if (digitCount >= 10) " " else m.value
        }
        return s
    }

    private fun isLikelyYear(digits: String): Boolean {
        if (digits.length != 4) return false
        val year = digits.toIntOrNull() ?: return false
        return year in 2020..2035
    }
}
