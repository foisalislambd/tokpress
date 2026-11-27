//! Configuration-file writers for known AI tools.
//!
//! Only the tokpress base URL is added. Existing user settings are merged and
//! preserved; invalid files are never rewritten. Every changed file is backed
//! up by [`Installer`] and restored by `tokpress uninstall`.

use std::path::Path;

use serde_json::{json, Map, Value};

use super::Installer;

pub(crate) fn configure(installer: &mut Installer, listen: &str) -> Result<(), String> {
    let root = format!("http://{listen}");
    let openai = format!("{root}/v1");

    configure_opencode(installer, &openai)?;
    configure_claude(installer, &root)?;
    configure_cline(installer, &openai)?;
    configure_continue(installer, &openai)?;
    configure_aider(installer, &openai, &root)?;
    Ok(())
}

fn configure_opencode(installer: &mut Installer, base: &str) -> Result<(), String> {
    let path = installer.paths.opencode.clone();
    let jsonc = installer.paths.opencode_jsonc.clone();
    if jsonc.is_file() && !path.is_file() {
        installer.warn(format!(
            "skipped opencode config {} because {} contains comments; add the base URL manually",
            path.display(),
            jsonc.display()
        ));
        return Ok(());
    }
    let Some(mut root) = read_object(installer, &path, "opencode")? else {
        return Ok(());
    };
    if root.get("$schema").is_none() {
        root.insert(
            "$schema".to_string(),
            Value::String("https://opencode.ai/config.json".to_string()),
        );
    }
    let providers = child_object(&mut root, "provider", "opencode")?;
    let anthropic = root_url(base);
    for (name, value) in [("openai", base.to_string()), ("anthropic", anthropic)] {
        let provider = providers
            .entry(name.to_string())
            .or_insert_with(|| json!({}));
        let Some(provider) = provider.as_object_mut() else {
            return skip_invalid(installer, "opencode", &path);
        };
        let options = child_object(provider, "options", "opencode")?;
        options.insert("baseURL".to_string(), Value::String(value));
    }
    write_json(installer, &path, &root)
}

fn configure_claude(installer: &mut Installer, root_url: &str) -> Result<(), String> {
    let path = installer.paths.claude.clone();
    let Some(mut root) = read_object(installer, &path, "Claude Code")? else {
        return Ok(());
    };
    let env = child_object(&mut root, "env", "Claude Code")?;
    env.insert(
        "ANTHROPIC_BASE_URL".to_string(),
        Value::String(root_url.to_string()),
    );
    write_json(installer, &path, &root)
}

fn configure_cline(installer: &mut Installer, base: &str) -> Result<(), String> {
    let path = installer.paths.cline.clone();
    let Some(mut root) = read_object(installer, &path, "Cline")? else {
        return Ok(());
    };
    root.insert(
        "openAiBaseUrl".to_string(),
        Value::String(base.to_string()),
    );
    write_json(installer, &path, &root)
}

fn configure_continue(installer: &mut Installer, base: &str) -> Result<(), String> {
    let path = installer.paths.continue_config.clone();
    let Some(mut root) = read_object(installer, &path, "Continue")? else {
        return Ok(());
    };
    let models = root
        .entry("models".to_string())
        .or_insert_with(|| Value::Array(Vec::new()));
    let Some(models) = models.as_array_mut() else {
        return skip_invalid(installer, "Continue", &path);
    };
    let entry = models.iter_mut().find(|model| {
        model.get("title").and_then(Value::as_str) == Some("tokpress")
    });
    match entry {
        Some(model) => {
            let Some(model) = model.as_object_mut() else {
                return skip_invalid(installer, "Continue", &path);
            };
            model.insert("apiBase".to_string(), Value::String(base.to_string()));
        }
        None => models.push(json!({
            "title": "tokpress",
            "provider": "openai",
            "model": "gpt-4o-mini",
            "apiBase": base,
        })),
    }
    write_json(installer, &path, &root)
}

fn configure_aider(
    installer: &mut Installer,
    openai_base: &str,
    anthropic_base: &str,
) -> Result<(), String> {
    let path = installer.paths.aider.clone();
    let existing = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => {
            installer.warn(format!("could not read Aider config {}: {error}", path.display()));
            return Ok(());
        }
    };
    let mut text = merge_yaml_scalar(&existing, "openai-api-base", openai_base);
    text = merge_yaml_scalar(&text, "anthropic-api-base", anthropic_base);
    installer.write_file(&path, text.as_bytes())?;
    Ok(())
}

fn root_url(openai_base: &str) -> String {
    openai_base
        .strip_suffix("/v1")
        .unwrap_or(openai_base)
        .to_string()
}

fn read_object(
    installer: &mut Installer,
    path: &Path,
    tool: &str,
) -> Result<Option<Map<String, Value>>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Some(Map::new()));
        }
        Err(error) => {
            installer.warn(format!(
                "could not read {tool} config {}: {error}",
                path.display()
            ));
            return Ok(None);
        }
    };
    if text.trim().is_empty() {
        return Ok(Some(Map::new()));
    }
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(object)) => Ok(Some(object)),
        Ok(_) => {
            installer.warn(format!(
                "skipped {tool} config {} because it is not a JSON object",
                path.display()
            ));
            Ok(None)
        }
        Err(_) => {
            installer.warn(format!(
                "skipped {tool} config {} because it is not valid JSON; nothing was changed",
                path.display()
            ));
            Ok(None)
        }
    }
}

fn child_object<'a>(
    root: &'a mut Map<String, Value>,
    key: &str,
    tool: &str,
) -> Result<&'a mut Map<String, Value>, String> {
    let value = root.entry(key.to_string()).or_insert_with(|| json!({}));
    value.as_object_mut().ok_or_else(|| {
        format!("{tool} config has a non-object `{key}` value; nothing was changed")
    })
}

fn skip_invalid(installer: &mut Installer, tool: &str, path: &Path) -> Result<(), String> {
    installer.warn(format!(
        "skipped {tool} config {} because its shape is unsupported; nothing was changed",
        path.display()
    ));
    Ok(())
}

fn write_json(
    installer: &mut Installer,
    path: &Path,
    object: &Map<String, Value>,
) -> Result<(), String> {
    let mut text = serde_json::to_string_pretty(object)
        .map_err(|error| format!("cannot encode {}: {error}", path.display()))?;
    text.push('\n');
    installer.write_file(path, text.as_bytes())?;
    Ok(())
}

/// Replace the first `key: value` line (or append one), preserving comments
/// and every other line in a small YAML config.
pub(crate) fn merge_yaml_scalar(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let replacement = format!("{key}: {value}");
    let mut replaced = false;
    for line in &mut lines {
        let trimmed = line.trim_start();
        let Some(rest) = trimmed.strip_prefix(key) else {
            continue;
        };
        if !rest.trim_start().starts_with(':') {
            continue;
        }
        if !replaced {
            *line = replacement.clone();
            replaced = true;
        }
    }
    if replaced {
        // Drop duplicate keys: the first one now carries the managed value.
        let mut seen = false;
        lines.retain(|line| {
            let trimmed = line.trim_start();
            let Some(rest) = trimmed.strip_prefix(key) else {
                return true;
            };
            if !rest.trim_start().starts_with(':') {
                return true;
            }
            if !seen {
                seen = true;
                true
            } else {
                false
            }
        });
    } else {
        lines.push(replacement);
    }
    let mut output = lines.join("\n");
    output.push('\n');
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_merge_preserves_comments_and_other_keys() {
        let input = "# my settings\nmodel: gpt-4o\nopenai-api-base: https://old.example/v1\n";
        let output = merge_yaml_scalar(input, "openai-api-base", "http://127.0.0.1:8787/v1");
        assert!(output.contains("# my settings"));
        assert!(output.contains("model: gpt-4o"));
        assert!(output.contains("openai-api-base: http://127.0.0.1:8787/v1"));
        assert_eq!(output.matches("openai-api-base:").count(), 1);
        assert_eq!(
            output,
            merge_yaml_scalar(&output, "openai-api-base", "http://127.0.0.1:8787/v1")
        );
    }

    #[test]
    fn yaml_merge_appends_missing_key_once() {
        let output = merge_yaml_scalar("model: gpt-4o\n", "anthropic-api-base", "http://x");
        assert!(output.contains("anthropic-api-base: http://x"));
        assert_eq!(
            output.matches("anthropic-api-base:").count(),
            1,
            "{output}"
        );
        assert_eq!(
            output,
            merge_yaml_scalar(&output, "anthropic-api-base", "http://x")
        );
    }

    #[test]
    fn openai_base_turns_into_the_anthropic_root() {
        assert_eq!(
            root_url("http://127.0.0.1:8787/v1"),
            "http://127.0.0.1:8787"
        );
        assert_eq!(root_url("http://127.0.0.1:8787"), "http://127.0.0.1:8787");
    }
}
