package dev.meshlink.notif

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class OtpExtractorTest {

    @Test
    fun extractsStandardSixDigitOtp() {
        assertEquals(
            "482910",
            OtpExtractor.extract("Messages", "Your verification code is 482910. Valid for 5 minutes.")
        )
        assertEquals(
            "918273",
            OtpExtractor.extract("Bank Alert", "OTP: 918273 to login to your account.")
        )
    }

    @Test
    fun extractsFourAndEightDigitCodes() {
        assertEquals(
            "7391",
            OtpExtractor.extract("Auth", "Your one-time PIN is 7391")
        )
        assertEquals(
            "12345678",
            OtpExtractor.extract("Security", "Use 2FA passcode 12345678 to sign in")
        )
    }

    @Test
    fun handlesHyphenatedAndGooglePrefixedCodes() {
        assertEquals(
            "123456",
            OtpExtractor.extract("GitHub", "Use 123-456 as your sign-in code.")
        )
        assertEquals(
            "123456",
            OtpExtractor.extract("Google", "G-123456 is your Google verification code.")
        )
        assertEquals(
            "12345678",
            OtpExtractor.extract("MFA", "Your auth code is 1234-5678")
        )
    }

    @Test
    fun prefersBodyOverSenderShortcodeInTitle() {
        assertEquals(
            "849201",
            OtpExtractor.extract("32665", "Your confirmation code is 849201")
        )
    }

    @Test
    fun fallsBackToTitleWhenCodeOnlyInTitle() {
        assertEquals(
            "604921",
            OtpExtractor.extract("OTP 604921", "Expires in 2 minutes")
        )
    }

    @Test
    fun requiresContextKeyword() {
        assertNull(OtpExtractor.extract("Alice", "Meet me at room 482910"))
        assertNull(OtpExtractor.extract("Delivery", "Package 123456 arrived"))
        assertNull(OtpExtractor.extract("Opinion", "Spindle 4829 is broken"))
    }

    @Test
    fun rejectsYears() {
        assertNull(OtpExtractor.extract("Security", "Please confirm your 2025 account settings"))
        assertNull(OtpExtractor.extract("Verify", "Verify your email before 2030"))
        assertNull(OtpExtractor.extract("Login", "New login alert in 2020"))
        assertNull(OtpExtractor.extract("Auth", "Security update 2035"))
    }

    @Test
    fun rejectsCurrencyAmounts() {
        assertNull(OtpExtractor.extract("Bank", "Confirm payment of $1234 at store"))
        assertNull(OtpExtractor.extract("Bank", "Verify debit of ₹5000 from account"))
        assertNull(OtpExtractor.extract("Bank", "Auth request for Rs. 1234 completed"))
        assertNull(OtpExtractor.extract("Bank", "Confirm INR 4500 transfer"))
    }

    @Test
    fun extractsOtpDespiteCurrencyDateAndPhoneInSameMessage() {
        assertEquals(
            "739104",
            OtpExtractor.extract(
                "HDFC Bank",
                "OTP for Rs. 5000 purchase on 12/05/2025 is 739104. Call 1-800-555-0199 if not you."
            )
        )
        assertEquals(
            "551290",
            OtpExtractor.extract(
                "Card Security",
                "Verify $1234.50 charge on 2025-11-25 with code 551290. Help: +91 98765 43210"
            )
        )
    }

    @Test
    fun rejectsDatesAndTimes() {
        assertNull(OtpExtractor.extract("Confirm", "Confirm appointment on 2025-11-25 at 14:30"))
        assertNull(OtpExtractor.extract("Verify", "Verify schedule for 11/25/2025"))
        assertNull(OtpExtractor.extract("Security", "Login on 05-12-2024"))
    }

    @Test
    fun rejectsPhoneNumbers() {
        assertNull(OtpExtractor.extract("Security", "Call 1-800-555-0199 to verify your login"))
        assertNull(OtpExtractor.extract("Support", "Verify by calling +91 98765 43210"))
        assertNull(OtpExtractor.extract("Auth", "Confirm via (555) 123-4567 or 9876543210"))
    }

    @Test
    fun ignoresNineDigitNumbersAndAlphanumericTokens() {
        assertNull(OtpExtractor.extract("Verify", "Reference 123456789 for verification"))
        assertNull(OtpExtractor.extract("Security", "Token abc12345 for auth"))
    }
}
