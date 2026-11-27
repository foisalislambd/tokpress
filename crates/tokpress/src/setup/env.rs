//! Persistent base-URL environment variables for `tokpress setup`.

use std::path::Path;

use super::{Installer, ENV_BEGIN, ENV_END};

/// Base URLs written for the usual OpenAI/Anthropic/OpenRouter/Gemini-style
/// clients. The suffix is appended to `http://<listen>`; an empty suffix is
/// the root URL used by Anthropic SDKs.
pub(crate) fn base_vars(listen: &str) -> Vec<(&'static str, String)> {
    let root = format!("http://{listen}");
    let var = |suffix: &str| {
        if suffix.is_empty() {
            root.clone()
        } else {
            format!("{root}{suffix}")
        }
    };
    vec![
        ("OPENAI_BASE_URL", var("/v1")),
        ("OPENAI_API_BASE", var("/v1")),
        ("ANTHROPIC_BASE_URL", var("")),
        ("OPENROUTER_BASE_URL", var("/openrouter/v1")),
        ("OPENROUTER_API_BASE", var("/openrouter/v1")),
        ("GEMINI_BASE_URL", var("/gemini/v1beta/openai")),
        ("GEMINI_API_BASE", var("/gemini/v1beta/openai")),
        ("GOOGLE_GEMINI_BASE_URL", var("/gemini/v1beta/openai")),
        ("GROQ_BASE_URL", var("/groq/v1")),
        ("DEEPSEEK_BASE_URL", var("/deepseek/v1")),
        ("TOGETHER_BASE_URL", var("/together/v1")),
    ]
}

pub(crate) fn configure(installer: &mut Installer, listen: &str) -> Result<(), String> {
    let vars = base_vars(listen);
    let env_file = installer.paths.env_file.clone();
    let mut text = String::new();
    text.push_str("# Managed by tokpress setup. Re-run `tokpress setup` to update.\n");
    text.push_str("# Remove with `tokpress uninstall`. These are local proxy URLs, not keys.\n");
    for (name, value) in &vars {
        text.push_str(&format!("export {name}={}\n", shell_quote(value)));
    }
    installer.write_file(&env_file, text.as_bytes())?;

    let profiles = installer.paths.profiles.clone();
    for profile in profiles {
        let existing = match std::fs::read_to_string(&profile) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(error) => {
                installer.warn(format!(
                    "could not read shell profile {}: {error}",
                    profile.display()
                ));
                continue;
            }
        };
        let updated = merge_profile(&existing, &env_file);
        installer.write_file(&profile, updated.as_bytes())?;
    }
    Ok(())
}

pub(crate) fn managed_block(env_file: &Path) -> String {
    let path = shell_quote(&env_file.display().to_string());
    format!(
        "{ENV_BEGIN}\n# Added by tokpress; remove with `tokpress uninstall`.\nif [ -f {path} ]; then\n    . {path}\nfi\n{ENV_END}\n"
    )
}

pub(crate) fn merge_profile(existing: &str, env_file: &Path) -> String {
    let stripped = strip_managed_block(existing);
    let mut output = stripped.trim_end_matches('\n').to_string();
    if !output.is_empty() {
        output.push_str("\n\n");
    }
    output.push_str(&managed_block(env_file));
    output
}

fn strip_managed_block(text: &str) -> String {
    let Some(start) = text.find(ENV_BEGIN) else {
        return text.to_string();
    };
    let end = text[start..]
        .find(ENV_END)
        .map(|offset| start + offset + ENV_END.len());
    let end = match end {
        Some(end) => end,
        // A half-written block must not leave a broken `if` in the profile.
        None => text.len(),
    };
    let mut output = String::with_capacity(text.len());
    output.push_str(&text[..start]);
    // Drop the line break immediately after the end marker, if present.
    let rest = text[end..].strip_prefix('\n').unwrap_or(&text[end..]);
    output.push_str(rest);
    output
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_urls_match_the_documented_routes() {
        let vars = base_vars("127.0.0.1:8787");
        let get = |name: &str| {
            vars.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.as_str())
                .unwrap()
        };
        assert_eq!(get("OPENAI_BASE_URL"), "http://127.0.0.1:8787/v1");
        assert_eq!(get("ANTHROPIC_BASE_URL"), "http://127.0.0.1:8787");
        assert_eq!(
            get("OPENROUTER_BASE_URL"),
            "http://127.0.0.1:8787/openrouter/v1"
        );
        assert_eq!(
            get("GEMINI_BASE_URL"),
            "http://127.0.0.1:8787/gemini/v1beta/openai"
        );
        for (_, value) in &vars {
            assert!(value.starts_with("http://127.0.0.1:8787"));
            assert!(!value.contains("sk-"));
        }
    }

    #[test]
    fn profile_merge_is_idempotent_and_keeps_user_lines() {
        let path = Path::new("/home/dev/.config/tokpress/env.sh");
        let first = merge_profile("export KEEP=1\n", path);
        let second = merge_profile(&first, path);
        assert_eq!(first, second);
        assert_eq!(second.matches(ENV_BEGIN).count(), 1);
        assert!(second.contains("export KEEP=1"));
    }

    #[test]
    fn unterminated_managed_block_is_replaced_instead_of_duplicated() {
        let path = Path::new("/tmp/env.sh");
        let broken = format!("export KEEP=1\n{ENV_BEGIN}\nif [ -f /tmp/env.sh ]; then\n");
        let merged = merge_profile(&broken, path);
        assert_eq!(merged.matches(ENV_BEGIN).count(), 1);
        assert_eq!(merged.matches(ENV_END).count(), 1);
        assert!(merged.contains("export KEEP=1"));
    }

    #[test]
    fn shell_quoting_handles_spaces_and_quotes() {
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
    }
}
