use crate::classify::capitalised;

/// Turns a model ID into the name people use: `claude-opus-5-6` becomes
/// `Opus 5.6`, and `gpt-5.3-codex` becomes `GPT-5.3 Codex`.
pub(crate) fn pretty_model(id: &str) -> String {
    let id = id.rsplit('/').next().unwrap_or(id);
    let id = id.split('[').next().unwrap_or(id);
    let (is_claude, rest) = match id.strip_prefix("claude-") {
        Some(rest) => (true, rest),
        None => (false, id),
    };

    let mut words: Vec<String> = Vec::new();
    let mut version = String::new();
    for part in rest.split(['-', ' ', '_']).filter(|p| !p.is_empty()) {
        let is_number = part.chars().all(|c| c.is_ascii_digit() || c == '.');
        if is_number && part.len() >= 8 {
            continue; // A release date.
        }
        if is_number {
            if !version.is_empty() {
                version.push('.');
            }
            version.push_str(part);
            continue;
        }
        if !is_claude && !version.is_empty() {
            words.push(std::mem::take(&mut version));
        }
        words.push(match part {
            "gpt" => "GPT".to_owned(),
            _ => capitalised(part),
        });
    }
    // Older Claude IDs put the version first: `claude-3-5-sonnet`.
    if !version.is_empty() {
        words.push(version);
    }
    words.join(" ").replacen("GPT ", "GPT-", 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_ids_become_names() {
        let cases = [
            ("claude-opus-5-6", "Opus 5.6"),
            ("claude-haiku-4-5-20251001", "Haiku 4.5"),
            ("claude-3-5-sonnet-20241022", "Sonnet 3.5"),
            ("claude-opus-5-6[1m]", "Opus 5.6"),
            ("gpt-5.3-codex", "GPT-5.3 Codex"),
            ("gpt-5", "GPT-5"),
            ("xai/grok-4-fast", "Grok 4 Fast"),
            ("o3", "O3"),
            ("Opus 5.6", "Opus 5.6"),
            ("", ""),
        ];
        for (id, expected) in cases {
            assert_eq!(pretty_model(id), expected, "{id}");
        }
    }
}
