//! Design layer 3: cache-friendly ordering and prompt-prefix protection.
//!
//! tokpress never reorders messages, tool definitions or any other request
//! field, and it only rewrites tool-result text in place. On top of that, this
//! module computes a *cache boundary*: a number of leading messages/items that
//! must stay byte-identical so a provider prompt cache can keep hitting.
//!
//! Two rules are supported:
//!
//! * `protect_prefix_messages` keeps the first N messages/items untouched. It
//!   is opt-in (default `0`) because some clients start a conversation with a
//!   tool result.
//! * `respect_cache_control` (default on) honours Anthropic-style
//!   `cache_control` markers. The provider caches the request prefix up to and
//!   including the last marker, so every message at or before that marker is
//!   left completely unchanged. Rewriting it would invalidate the cache.
//!
//! Because serialisation is deterministic (stable key order from the request,
//! compact output, no reordering), an unchanged message serialises to the same
//! bytes on every turn. Content after the boundary may still be compressed.

use serde_json::Value;

/// Cache-friendly prefix configuration for layer 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CacheConfig {
    /// Number of leading messages/items that are never rewritten.
    ///
    /// Default `0`: compression starts at the first eligible tool result, and
    /// the prefix before it is still stable because rewrites are in-place and
    /// deterministic.
    pub protect_prefix_messages: usize,
    /// Never rewrite content up to and including the last `cache_control`
    /// marker in the conversation (default `true`).
    pub respect_cache_control: bool,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            protect_prefix_messages: 0,
            respect_cache_control: true,
        }
    }
}

/// Cache boundary for OpenAI chat-completions `messages`.
pub(crate) fn chat_boundary(root: &Value, config: &CacheConfig) -> usize {
    boundary_for(root.get("messages").and_then(Value::as_array), config)
}

/// Cache boundary for OpenAI Responses `input` items.
pub(crate) fn responses_boundary(root: &Value, config: &CacheConfig) -> usize {
    boundary_for(root.get("input").and_then(Value::as_array), config)
}

/// Cache boundary for Anthropic `messages`.
pub(crate) fn anthropic_boundary(root: &Value, config: &CacheConfig) -> usize {
    boundary_for(root.get("messages").and_then(Value::as_array), config)
}

/// Cache boundary for native Gemini `contents`.
///
/// Native Gemini has no `cache_control` markers, but the prefix guard still
/// protects leading conversation entries. A marker inside a `parts` entry is
/// also honoured if a compatible client sends one.
pub(crate) fn gemini_boundary(root: &Value, config: &CacheConfig) -> usize {
    boundary_for(root.get("contents").and_then(Value::as_array), config)
}

fn boundary_for(items: Option<&Vec<Value>>, config: &CacheConfig) -> usize {
    let Some(items) = items else {
        return 0;
    };
    let prefix = config.protect_prefix_messages.min(items.len());
    if !config.respect_cache_control {
        return prefix;
    }
    let marked = items
        .iter()
        .rposition(has_cache_control)
        .map(|index| index + 1)
        .unwrap_or(0);
    prefix.max(marked)
}

/// Whether a message/item (or any content block inside it) carries an
/// Anthropic-style `cache_control` marker.
///
/// Only the message object and its `content` are inspected. Tool-call
/// arguments and other unrelated fields are not scanned, so a user payload
/// cannot accidentally make a message look cacheable.
pub(crate) fn has_cache_control(value: &Value) -> bool {
    let Some(object) = value.as_object() else {
        return false;
    };
    if object.contains_key("cache_control") {
        return true;
    }
    object.get("content").map(contains_marker).unwrap_or(false)
        || object.get("parts").map(contains_marker).unwrap_or(false)
}

fn contains_marker(value: &Value) -> bool {
    match value {
        Value::Object(object) => {
            object.contains_key("cache_control") || object.values().any(contains_marker)
        }
        Value::Array(items) => items.iter().any(contains_marker),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn default_protects_nothing_but_respects_markers() {
        let config = CacheConfig::default();
        assert_eq!(config.protect_prefix_messages, 0);
        assert!(config.respect_cache_control);
    }

    #[test]
    fn marker_on_a_message_protects_through_that_message() {
        let root = json!({
            "messages": [
                {"role": "user", "content": [{"type": "text", "text": "hello"}]},
                {"role": "assistant", "content": [{
                    "type": "tool_use", "id": "t", "name": "shell", "input": {}
                }]},
                {"role": "user", "content": [{
                    "type": "tool_result", "tool_use_id": "t",
                    "content": "ok",
                    "cache_control": {"type": "ephemeral"}
                }]},
                {"role": "assistant", "content": [{"type": "text", "text": "done"}]}
            ]
        });
        assert_eq!(anthropic_boundary(&root, &CacheConfig::default()), 3);
    }

    #[test]
    fn last_marker_wins_and_markers_can_nest_in_content_blocks() {
        let root = json!({
            "messages": [
                {"content": [{"type": "text", "text": "a", "cache_control": {"type": "ephemeral"}}]},
                {"content": "plain"},
                {"content": [{"type": "tool_result", "tool_use_id": "t", "content": [
                    {"type": "text", "text": "b", "cache_control": {"type": "ephemeral"}}
                ]}]},
                {"content": "tail"}
            ]
        });
        assert_eq!(anthropic_boundary(&root, &CacheConfig::default()), 3);
    }

    #[test]
    fn prefix_guard_and_marker_guard_take_the_larger_boundary() {
        let root = json!({
            "messages": [
                {"content": "zero"},
                {"content": [{"type": "text", "text": "one"}]},
                {"content": [{"type": "text", "text": "two", "cache_control": {"type": "ephemeral"}}]},
                {"content": "three"}
            ]
        });
        let config = CacheConfig {
            protect_prefix_messages: 1,
            respect_cache_control: true,
        };
        assert_eq!(anthropic_boundary(&root, &config), 3);
        let prefix_only = CacheConfig {
            protect_prefix_messages: 2,
            respect_cache_control: false,
        };
        assert_eq!(anthropic_boundary(&root, &prefix_only), 2);
    }

    #[test]
    fn prefix_guard_is_capped_at_the_conversation_length() {
        let root = json!({"messages": [{"content": "only"}]});
        let config = CacheConfig {
            protect_prefix_messages: 9,
            respect_cache_control: true,
        };
        assert_eq!(chat_boundary(&root, &config), 1);
        assert_eq!(responses_boundary(&json!({"input": []}), &config), 0);
        assert_eq!(chat_boundary(&json!({}), &config), 0);
    }

    #[test]
    fn gemini_contents_honour_prefix_and_part_markers() {
        let root = json!({
            "contents": [
                {"role": "user", "parts": [{"text": "zero"}]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "shell", "response": {"result": "one"}}
                }]},
                {"role": "model", "parts": [{
                    "text": "two", "cache_control": {"type": "ephemeral"}
                }]},
                {"role": "user", "parts": [{"text": "three"}]}
            ]
        });
        assert_eq!(gemini_boundary(&root, &CacheConfig::default()), 3);

        let prefix_only = CacheConfig {
            protect_prefix_messages: 1,
            respect_cache_control: false,
        };
        assert_eq!(gemini_boundary(&root, &prefix_only), 1);
        assert_eq!(gemini_boundary(&json!({}), &prefix_only), 0);
    }

    #[test]
    fn markers_are_found_in_openai_content_parts_too() {
        let root = json!({
            "messages": [
                {"role": "tool", "content": [{
                    "type": "text", "text": "result",
                    "cache_control": {"type": "ephemeral"}
                }]},
                {"role": "tool", "content": "later"}
            ]
        });
        assert_eq!(chat_boundary(&root, &CacheConfig::default()), 1);
        let disabled = CacheConfig {
            respect_cache_control: false,
            ..CacheConfig::default()
        };
        assert_eq!(chat_boundary(&root, &disabled), 0);
    }

    #[test]
    fn tool_call_arguments_do_not_create_markers() {
        let root = json!({
            "messages": [{
                "role": "assistant",
                "content": null,
                "tool_calls": [{
                    "id": "c", "type": "function",
                    "function": {
                        "name": "shell",
                        "arguments": "{\"cache_control\":{\"type\":\"ephemeral\"}}"
                    }
                }]
            }]
        });
        assert_eq!(chat_boundary(&root, &CacheConfig::default()), 0);
    }
}
