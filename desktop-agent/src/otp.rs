//! Context-aware one-time password (OTP) extraction for mirrored phone notifications.
//!
//! Pure-Rust, zero-dependency extractor that only activates when an OTP/verification keyword is
//! present and filters out common false positives (years, currencies, dates, phone numbers).

#![forbid(unsafe_code)]

/// Extract a 4–8 digit numeric OTP from a notification's `title` and `text`, if the message
/// contains an authentication/verification keyword and a valid code candidate.
///
/// Handles hyphenated or spaced splits like `123-456` → `123456` and single-letter prefixed codes
/// like `G-123456` → `123456`, while rejecting standalone years (`2020..=2035`), currency amounts
/// (`$1234`, `₹5000`, `Rs. 1234`), dates (`12/25/2026`), and 10+ digit phone numbers.
pub fn extract_otp(title: &str, text: &str) -> Option<String> {
    if !has_otp_keyword(title) && !has_otp_keyword(text) {
        return None;
    }
    extract_candidate(text).or_else(|| extract_candidate(title))
}

fn has_otp_keyword(s: &str) -> bool {
    let lower = s.to_lowercase();

    const PHRASES: &[&str] = &[
        "sign-in",
        "sign in",
        "log-in",
        "log in",
        "one-time",
        "one time",
        "password-reset",
        "password reset",
        "reset password",
        "two-factor",
        "two factor",
    ];
    for phrase in PHRASES {
        if contains_bounded(&lower, phrase) {
            return true;
        }
    }

    // Check individual alphanumeric words.
    for word in lower.split(|c: char| !c.is_ascii_alphanumeric()) {
        if word.is_empty() {
            continue;
        }
        let is_exact = matches!(
            word,
            "otp" | "code" | "pin" | "passcode" | "login" | "signin" | "2fa" | "mfa" | "security"
        );
        let is_prefix =
            word.starts_with("verif") || word.starts_with("auth") || word.starts_with("confirm");
        if is_exact || is_prefix {
            return true;
        }
    }

    false
}

/// True if `needle` appears in `haystack` with non-alphanumeric boundaries on both sides.
fn contains_bounded(haystack: &str, needle: &str) -> bool {
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(needle) {
        let idx = start + rel;
        let end = idx + needle.len();
        let before_ok = haystack[..idx]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_ascii_alphanumeric());
        let after_ok = haystack[end..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_ascii_alphanumeric());
        if before_ok && after_ok {
            return true;
        }
        start = idx + needle.len().min(1);
        while start < haystack.len() && !haystack.is_char_boundary(start) {
            start += 1;
        }
    }
    false
}

/// A contiguous run of ASCII digits within the input string.
#[derive(Debug, Clone, Copy)]
struct DigitRun {
    start: usize,
    end: usize,
}

impl DigitRun {
    fn len(self) -> usize {
        self.end - self.start
    }
}

/// Scan `s` for the first valid 4–8 digit OTP candidate.
fn extract_candidate(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut runs = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            runs.push(DigitRun { start, end: i });
        } else {
            i += 1;
        }
    }

    // Walk runs grouped into chains separated by a single `-` or ` `.
    // Grouping prevents extracting fragments out of formatted phone numbers (`555-123-4567`,
    // `98765 43210`) or hyphenated dates (`2026-12-25`).
    let mut idx = 0;
    while idx < runs.len() {
        let chain_start = idx;
        let mut chain_end = idx + 1;
        while chain_end < runs.len() {
            let gap = &s[runs[chain_end - 1].end..runs[chain_end].start];
            if gap == "-" || gap == " " {
                chain_end += 1;
            } else {
                break;
            }
        }

        let chain = &runs[chain_start..chain_end];
        let total_digits: usize = chain.iter().map(|r| r.len()).sum();

        // A chain of 3+ digit groups connected by `-` or ` ` is a phone number, date, or card
        // number (e.g. `555-123-4567`, `2026-12-25`, `12-25-2026`); reject the entire chain.
        // Likewise, any chain totaling >= 10 digits (`98765 43210`) is a phone/account number.
        if chain.len() >= 3 || total_digits >= 10 {
            idx = chain_end;
            continue;
        }

        if chain.len() == 2 {
            let a = chain[0];
            let b = chain[1];
            let gap = &s[a.end..b.start];
            // Merge two groups (e.g. `123-456`, `123 456`, `1234-5678`) when both groups have
            // 2..=4 digits and their combined length is 4..=8.
            if (2..=4).contains(&a.len())
                && (2..=4).contains(&b.len())
                && (4..=8).contains(&total_digits)
                && (gap == "-" || gap == " ")
            {
                let mut combined = String::with_capacity(total_digits);
                combined.push_str(&s[a.start..a.end]);
                combined.push_str(&s[b.start..b.end]);
                if is_valid_span(s, a.start, b.end, &combined) {
                    return Some(combined);
                }
            } else {
                // Groups were not a split pair (e.g. "Step 1 482910"); check each run individually.
                for &run in chain {
                    if (4..=8).contains(&run.len()) {
                        let code = &s[run.start..run.end];
                        if is_valid_span(s, run.start, run.end, code) {
                            return Some(code.to_owned());
                        }
                    }
                }
            }
        } else {
            let run = chain[0];
            if (4..=8).contains(&run.len()) {
                let code = &s[run.start..run.end];
                if is_valid_span(s, run.start, run.end, code) {
                    return Some(code.to_owned());
                }
            }
        }

        idx = chain_end;
    }

    None
}

fn is_valid_span(s: &str, start: usize, end: usize, digits: &str) -> bool {
    // Reject standalone years 2020..=2035.
    if digits.len() == 4 {
        if let Ok(year) = digits.parse::<u32>() {
            if (2020..=2035).contains(&year) {
                return false;
            }
        }
    }

    let before = &s[..start];
    let after = &s[end..];

    // Check immediate right boundary:
    // - Reject glued letters (`1234px`, `1234abc`).
    // - Reject date/path slash (`2026/05`), decimal/dot-date (`1234.50`, `12.25.2026`),
    //   comma-formatted numbers (`1,234`), time (`12:30`), or percent (`1000%`).
    if let Some(next) = after.chars().next() {
        if next.is_ascii_alphanumeric() || next == '%' {
            return false;
        }
        if matches!(next, '/' | '.' | ',' | ':') {
            let after_punct = &after[next.len_utf8()..];
            if after_punct
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_digit())
            {
                return false;
            }
        }
    }

    // Check immediate left boundary:
    // - Reject phone country-code `+` (`+12345`).
    // - Reject date/path slash (`12/25/2026`), decimal/dot-date (`12.25.2026`),
    //   comma-formatted numbers (`1,234`), or time (`12:30`).
    // - Reject glued letters (`abc123456`), EXCEPT single-letter hyphen prefix (`G-123456`).
    if let Some(prev) = before.chars().next_back() {
        if prev == '+' || prev.is_ascii_alphanumeric() {
            return false;
        }
        if matches!(prev, '/' | '.' | ',' | ':') {
            let before_punct = &before[..before.len() - prev.len_utf8()];
            if before_punct
                .chars()
                .next_back()
                .is_some_and(|c| c.is_ascii_digit())
            {
                return false;
            }
        }
        if prev == '-' {
            // Allow `G-123456` (single ASCII letter preceded by non-alphanumeric or start) or
            // standalone dash separator (preceded by whitespace), reject `word-123456` / `12-123456`.
            let before_dash = &before[..before.len() - 1];
            if let Some(c) = before_dash.chars().next_back() {
                if c.is_ascii_digit() {
                    return false;
                }
                if c.is_ascii_alphabetic() {
                    let before_letter = &before_dash[..before_dash.len() - c.len_utf8()];
                    if before_letter
                        .chars()
                        .next_back()
                        .is_some_and(|ch| ch.is_ascii_alphanumeric())
                    {
                        return false;
                    }
                }
            }
        }
    }

    // Reject currency prefixes: `$1234`, `₹5000`, `€1234`, `£1234`, `¥1234`, `Rs. 1234`, `INR 1234`, etc.
    !(has_currency_prefix(before) || has_currency_suffix(after))
}

fn has_currency_prefix(before: &str) -> bool {
    let trimmed = before.trim_end();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(last) = trimmed.chars().next_back() {
        if matches!(last, '$' | '₹' | '€' | '£' | '¥' | '¢') {
            return true;
        }
    }
    // Strip optional trailing `.` (e.g. `Rs.`).
    let word_end = trimmed.strip_suffix('.').unwrap_or(trimmed);
    let last_word: String = word_end
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    if last_word.is_empty() {
        return false;
    }
    let word_start = word_end.len() - last_word.len();
    let boundary_ok = word_end[..word_start]
        .chars()
        .next_back()
        .is_none_or(|c| !c.is_ascii_alphanumeric());
    if !boundary_ok {
        return false;
    }
    matches!(
        last_word.to_lowercase().as_str(),
        "rs" | "inr" | "usd" | "eur" | "gbp" | "cad" | "aud" | "jpy"
    )
}

fn has_currency_suffix(after: &str) -> bool {
    let trimmed = after.trim_start();
    let first_word: String = trimmed
        .chars()
        .take_while(|c| c.is_ascii_alphabetic())
        .collect();
    if first_word.is_empty() {
        return false;
    }
    matches!(
        first_word.to_lowercase().as_str(),
        "inr" | "usd" | "eur" | "gbp" | "rs" | "dollars" | "rupees"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_standard_six_digit_otp() {
        assert_eq!(
            extract_otp("Bank Alert", "Your OTP is 482910. Valid for 5 minutes."),
            Some("482910".into())
        );
    }

    #[test]
    fn extracts_google_prefixed_code() {
        assert_eq!(
            extract_otp("Messages", "G-123456 is your Google verification code."),
            Some("123456".into())
        );
    }

    #[test]
    fn extracts_hyphenated_and_spaced_codes() {
        assert_eq!(
            extract_otp("Login", "Your verification code is 123-456."),
            Some("123456".into())
        );
        assert_eq!(
            extract_otp("Sign-in", "Use 456 789 to complete sign-in."),
            Some("456789".into())
        );
        assert_eq!(
            extract_otp("2FA", "Security passcode: 1234-5678"),
            Some("12345678".into())
        );
    }

    #[test]
    fn extracts_four_digit_pin_and_keyword_in_title_only() {
        assert_eq!(
            extract_otp("Verification Code", "4829"),
            Some("4829".into())
        );
        assert_eq!(
            extract_otp("Password-reset: 739104", "Tap to continue"),
            Some("739104".into())
        );
    }

    #[test]
    fn rejects_messages_without_otp_keyword() {
        assert_eq!(
            extract_otp("Amazon", "Your order #482910 has shipped!"),
            None
        );
        assert_eq!(
            extract_otp("Spinning Studio", "Class room 4829 starts soon"),
            None
        );
    }

    #[test]
    fn rejects_standalone_years() {
        assert_eq!(
            extract_otp("Security Notice", "Updated privacy policy for 2025."),
            None
        );
        assert_eq!(extract_otp("Auth Policy", "Valid through 2030."), None);
    }

    #[test]
    fn rejects_currency_amounts() {
        assert_eq!(
            extract_otp("Bank", "Confirm payment of $1234 to Acme Corp."),
            None
        );
        assert_eq!(
            extract_otp("UPI", "Payment verification for ₹5000 complete."),
            None
        );
        assert_eq!(
            extract_otp("HDFC", "Security alert: Rs. 1234 debited from account."),
            None
        );
        assert_eq!(
            extract_otp("Card", "Verify charge of INR 4500.00 at Store."),
            None
        );
    }

    #[test]
    fn rejects_dates_and_phone_numbers() {
        assert_eq!(
            extract_otp("Security Alert", "Login detected on 12/25/2026."),
            None
        );
        assert_eq!(
            extract_otp(
                "Verification",
                "Call 9876543210 if you did not request this."
            ),
            None
        );
        assert_eq!(
            extract_otp("Auth Support", "Call 555-123-4567 or 98765 43210 for help."),
            None
        );
    }

    #[test]
    fn skips_currency_and_phone_to_extract_real_otp() {
        assert_eq!(
            extract_otp(
                "HDFC Bank",
                "OTP for Rs. 5000 purchase on 12/25/2026 is 739104. Call 9876543210 if not you."
            ),
            Some("739104".into())
        );
        assert_eq!(
            extract_otp("PayPal", "Confirm $1234 charge with MFA code 882194."),
            Some("882194".into())
        );
    }

    #[test]
    fn rejects_alphanumeric_tokens_and_decimals() {
        assert_eq!(
            extract_otp("Login", "Session ref123456 expired at 12:30."),
            None
        );
        assert_eq!(extract_otp("Confirm", "Balance is 1234.56 USD."), None);
    }
}
