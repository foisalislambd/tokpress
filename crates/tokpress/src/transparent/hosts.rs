//! Managed `/etc/hosts` block for transparent mode.
//!
//! Only a marked block is ever changed. `transparent disable` restores the
//! exact original bytes from its private backup, so comments, ordering and
//! unrelated entries are untouched.

use super::policy::Host;

/// Start marker of the managed block.
pub const HOSTS_BEGIN: &str = "# >>> tokpress transparent >>>";
/// End marker of the managed block.
pub const HOSTS_END: &str = "# <<< tokpress transparent <<<";

/// Render the managed hosts block for `hosts`.
pub fn render_block(hosts: &[Host]) -> String {
    let mut block = String::new();
    block.push_str(HOSTS_BEGIN);
    block.push('\n');
    block.push_str("# Managed by tokpress; remove with `tokpress transparent disable`.\n");
    for host in hosts {
        block.push_str(&format!("127.0.0.1 {host}\n"));
    }
    block.push_str(HOSTS_END);
    block.push('\n');
    block
}

/// Replace an existing managed block with one for `hosts`, keeping every other
/// line byte-for-byte.
///
/// A stale or half-written block is removed first so the file never contains
/// two conflicting mapping blocks.
pub fn merge(existing: &str, hosts: &[Host]) -> Result<String, String> {
    let stripped = strip_block(existing);
    let mut output = stripped.trim_end_matches('\n').to_string();
    if !output.is_empty() {
        output.push_str("\n\n");
    }
    output.push_str(&render_block(hosts));
    Ok(output)
}

/// Whether a text already contains a complete managed block.
pub fn has_block(text: &str) -> bool {
    text.contains(HOSTS_BEGIN) && text.contains(HOSTS_END)
}

fn strip_block(text: &str) -> String {
    let Some(start) = text.find(HOSTS_BEGIN) else {
        return text.to_string();
    };
    let end = text[start..]
        .find(HOSTS_END)
        .map(|offset| start + offset + HOSTS_END.len());
    let end = match end {
        Some(end) => end,
        // A half-written block must not leave `127.0.0.1` lines behind.
        None => text.len(),
    };
    let mut output = String::with_capacity(text.len());
    output.push_str(&text[..start]);
    let rest = text[end..].strip_prefix('\n').unwrap_or(&text[end..]);
    output.push_str(rest);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts() -> Vec<Host> {
        vec![
            "api.openai.com".to_string(),
            "api.anthropic.com".to_string(),
        ]
    }

    #[test]
    fn adds_a_marked_block_and_keeps_user_lines() {
        let original = "127.0.0.1 localhost\n# my comment\n";
        let merged = merge(original, &hosts()).unwrap();
        assert!(merged.starts_with("127.0.0.1 localhost\n# my comment\n"));
        assert!(merged.contains("127.0.0.1 api.openai.com"));
        assert!(merged.contains("127.0.0.1 api.anthropic.com"));
        assert_eq!(merged.matches(HOSTS_BEGIN).count(), 1);
        assert_eq!(merged.matches(HOSTS_END).count(), 1);
        assert!(has_block(&merged));
    }

    #[test]
    fn merge_is_idempotent() {
        let first = merge("127.0.0.1 localhost\n", &hosts()).unwrap();
        let second = merge(&first, &hosts()).unwrap();
        assert_eq!(first, second);
    }

    #[test]
    fn replacing_hosts_removes_the_old_block() {
        let first = merge("127.0.0.1 localhost\n", &hosts()).unwrap();
        let replacement = vec!["api.example.com".to_string()];
        let second = merge(&first, &replacement).unwrap();
        assert!(!second.contains("api.openai.com"));
        assert!(second.contains("127.0.0.1 api.example.com"));
        assert_eq!(second.matches(HOSTS_BEGIN).count(), 1);
    }

    #[test]
    fn unterminated_block_is_removed_instead_of_duplicated() {
        let broken = format!("127.0.0.1 localhost\n{HOSTS_BEGIN}\n127.0.0.1 old.example\n");
        let merged = merge(&broken, &hosts()).unwrap();
        assert!(!merged.contains("old.example"));
        assert_eq!(merged.matches(HOSTS_BEGIN).count(), 1);
        assert_eq!(merged.matches(HOSTS_END).count(), 1);
    }

    #[test]
    fn block_never_contains_credentials() {
        let text = render_block(&hosts());
        assert!(!text.contains("sk-"));
        assert!(!text.contains("Authorization"));
    }
}
