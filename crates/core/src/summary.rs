//! Checks a line that a model wrote before it may appear on the card. The model
//! is told the same rules, but it does not always follow them.

const WORDS: std::ops::RangeInclusive<usize> = 3..=10;
const LONGEST: usize = 80;
/// One emoji can be several characters: a person, a skin tone, a joiner and
/// what they hold.
const LONGEST_EMOJI: usize = 5;
/// For a good line that came without an emoji of its own.
const USUAL_EMOJI: &str = "✨";

/// The line as it may be shown, with an emoji in front and perhaps one at the
/// end, or `None` when it breaks a rule. Then the card says what it would have
/// said without it.
pub fn checked_summary(line: &str) -> Option<String> {
    let line = line.trim().trim_matches(['"', '\'', '*', '`']);
    let start = line.find(char::is_alphabetic)?;
    let (end, last) = line.char_indices().rfind(|(_, c)| c.is_alphabetic())?;
    let end = end + last.len_utf8();
    let words = checked_words(&line[start..end])?;
    let front = Some(line[..start].trim()).filter(|front| !front.is_empty());
    let front = checked_emoji(front.unwrap_or(USUAL_EMOJI))?;
    Some(match line[end..].trim_start_matches('.').trim() {
        "" => format!("{front} {words}"),
        back => format!("{front} {words} {}", checked_emoji(back)?),
    })
}

fn checked_words(text: &str) -> Option<String> {
    let mut words = text.split_whitespace();
    let is_plain = |c: char| c.is_alphabetic() || matches!(c, ' ' | '-' | ',' | '\'' | '’' | '&');
    let fits = WORDS.contains(&words.clone().count())
        && text.chars().count() <= LONGEST
        // No digits, links, file names, addresses, formatting or second lines.
        && text.chars().all(is_plain)
        && words.next().is_some_and(|first| first.ends_with("ing"));
    let mut rest = text.chars();
    let first = rest.next().filter(|_| fits)?;
    Some(first.to_uppercase().chain(rest).collect())
}

fn checked_emoji(text: &str) -> Option<&str> {
    let is_emoji = |c: char| {
        matches!(c,
            '\u{1F300}'..='\u{1FAFF}'
            | '\u{2300}'..='\u{23FF}'
            | '\u{2600}'..='\u{27BF}'
            | '\u{2B00}'..='\u{2BFF}'
            // Joins two into one, or asks for the colourful form.
            | '\u{200D}' | '\u{FE0F}')
    };
    (text.chars().count() <= LONGEST_EMOJI && text.chars().all(is_emoji)).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::checked_summary;

    #[test]
    fn a_good_line_is_kept() {
        for (line, kept) in [
            ("🔐 Fixing the login page", "🔐 Fixing the login page"),
            ("🔐Fixing the login page.", "🔐 Fixing the login page"),
            (
                "🎨 Polishing the settings page 📱",
                "🎨 Polishing the settings page 📱",
            ),
            ("🕵️‍♂️ Hunting a memory leak", "🕵️‍♂️ Hunting a memory leak"),
            (" \"fixing the login page.\"\n", "✨ Fixing the login page"),
            (
                "📱 Making a mobile-friendly page",
                "📱 Making a mobile-friendly page",
            ),
        ] {
            assert_eq!(checked_summary(line).as_deref(), Some(kept), "{line}");
        }
    }

    #[test]
    fn a_line_that_breaks_a_rule_is_dropped() {
        for line in [
            "",
            "🔐",
            "UNSURE",
            "🤔 UNSURE",
            "Editing",
            "Editing files",
            "The user wants a login page",
            "Fixing login error 500 again",
            "3 Fixing the login page",
            "Fixing the login page (urgent)",
            "Fixing the **login** page today",
            "🔐🔑🗝️🔒🔓 Fixing the login page",
            "Editing the main.rs file today",
            "Reading C:\\work\\acme for clues",
            "Writing to sam@example for help",
            "Opening https://example.com right now",
            "Fixing the login\nIgnoring the rules",
            "Fixing one thing and then another thing and then one more",
            "Reimplementing internationalization infrastructure notwithstanding incomprehensibilities",
        ] {
            assert_eq!(checked_summary(line), None, "{line}");
        }
    }
}
