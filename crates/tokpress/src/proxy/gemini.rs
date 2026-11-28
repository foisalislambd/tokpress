//! Native Google Gemini API request-body rewriting.
//!
//! Gemini's native API sends tool output as a `functionResponse.response`
//! object inside `contents[].parts[]`. Only string values in that response
//! object are compressed with the same conservative layer-1 pipeline used by
//! `tokpress trim`; user/model text, function-call arguments, tools and
//! `systemInstruction` are left semantically untouched.
//!
//! When explicitly enabled, the shared layer-2 prune/dedup rules also apply:
//! old large response strings become diagnostic-preserving stubs, and repeated
//! byte-identical reads of the same file become a reference to the first read.
//!
//! Both `generateContent` and `streamGenerateContent` request paths are
//! supported. Responses are never rewritten here (see the proxy server).

use serde_json::Value;

use super::body::{compress_text, compressed_json, BodyCompression, Edits};
use super::cache::{self, CacheConfig};
use super::prune::{self, PruneConfig};

/// Whether a request path is a native Gemini generation endpoint.
///
/// Route prefixes such as `/gemini/v1beta/models/...` are accepted, so only
/// the method suffix matters. Query strings and trailing slashes are ignored.
pub(crate) fn is_generate_endpoint(path: &str) -> bool {
    let path = path
        .split(['?', '#'])
        .next()
        .unwrap_or(path)
        .trim_end_matches('/');
    path.ends_with(":generateContent") || path.ends_with(":streamGenerateContent")
}

/// Extract a short, secret-free model label from a native Gemini path.
///
/// Native Gemini requests put the model in the URL
/// (`/v1beta/models/gemini-2.5-pro:generateContent`) rather than in the JSON
/// body. Only the final `models/<name>` segment before the action suffix is
/// used; the result is sanitised and lower-cased for estimator profiles.
pub(crate) fn model_from_path(path: &str) -> Option<String> {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    let before_action = path.split(':').next().unwrap_or(path);
    let name = before_action
        .rsplit_once("/models/")
        .map(|(_, name)| name)
        .or_else(|| before_action.strip_prefix("models/"))?;
    let name = name.trim_end_matches('/');
    if name.is_empty() || name.contains('/') {
        return None;
    }
    crate::tokens::sanitize_profile_label(name)
}

/// Compress tool output in a native Gemini request body.
///
/// Returns `None` when the path is not a Gemini generation endpoint, the body
/// is not valid JSON, no function response shrank, or the rewritten body would
/// not be smaller in both estimated tokens and bytes. Callers then forward the
/// original bytes unchanged.
#[cfg(test)]
pub(crate) fn compress_request_body(path: &str, body: &str) -> Option<BodyCompression> {
    compress_request_body_with_prune(path, body, &PruneConfig::default(), &CacheConfig::default())
}

/// Like [`compress_request_body`], but applies the layer-3 cache boundary and
/// the opt-in layer-2 prune/dedup rules.
///
/// Layer 2 runs before the layer-1 rewrite: old, large `functionResponse`
/// strings become stubs that keep every diagnostic line, and repeated reads of
/// the same file become a reference to the first read. Both steps are off by
/// default, and every rewrite is rejected unless the complete body is smaller
/// in both estimated tokens and bytes.
pub(crate) fn compress_request_body_with_prune(
    path: &str,
    body: &str,
    prune_config: &PruneConfig,
    cache_config: &CacheConfig,
) -> Option<BodyCompression> {
    if !is_generate_endpoint(path) {
        return None;
    }

    let mut value: Value = serde_json::from_str(body).ok()?;
    let protected_messages = cache::gemini_boundary(&value, cache_config);
    let deduped_reads = prune::dedup_gemini(&mut value, prune_config, protected_messages);
    let pruned_results = prune::prune_gemini(&mut value, prune_config, protected_messages);
    let chars_per_token = prune_config.chars_per_token;
    let tool_outputs = compress_contents(&mut value, protected_messages, chars_per_token);
    let edits = Edits {
        tool_outputs,
        pruned_results,
        deduped_reads,
        protected_messages,
    };
    compressed_json(body, &value, edits, chars_per_token)
}

fn compress_contents(root: &mut Value, protected: usize, chars_per_token: usize) -> usize {
    let Some(contents) = root.get_mut("contents").and_then(Value::as_array_mut) else {
        return 0;
    };
    let mut count = 0;
    for (index, content) in contents.iter_mut().enumerate() {
        if index < protected {
            continue;
        }
        let Some(parts) = content.get_mut("parts").and_then(Value::as_array_mut) else {
            continue;
        };
        for part in parts {
            let Some(function_response) = part
                .get_mut("functionResponse")
                .and_then(Value::as_object_mut)
            else {
                continue;
            };
            let Some(response) = function_response.get_mut("response") else {
                continue;
            };
            count += compress_strings(response, chars_per_token);
        }
    }
    count
}

/// Compress every string value in a function response object.
///
/// The response is an arbitrary JSON `Struct`; values can be nested objects or
/// arrays. Keys and non-string scalars are never changed. A short value that
/// the compressor cannot shrink is left exactly as it was.
fn compress_strings(value: &mut Value, chars_per_token: usize) -> usize {
    match value {
        Value::String(text) => compress_text(text, chars_per_token) as usize,
        Value::Array(items) => items
            .iter_mut()
            .map(|item| compress_strings(item, chars_per_token))
            .sum(),
        Value::Object(object) => object
            .values_mut()
            .map(|item| compress_strings(item, chars_per_token))
            .sum(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CARGO: &str = include_str!("../../tests/fixtures/cargo_test_output.txt");
    const READ: &str = include_str!("../../tests/fixtures/repeated_file_read.txt");

    fn gemini(body: Value) -> (Value, BodyCompression) {
        let original = body.to_string();
        let compressed = compress_request_body(
            "/gemini/v1beta/models/gemini-test:generateContent",
            &original,
        )
        .expect("function response should shrink");
        let output = serde_json::from_str(&compressed.text).expect("valid JSON");
        (output, compressed)
    }

    #[test]
    fn compresses_function_response_strings_and_keeps_failures() {
        let input = json!({
            "contents": [
                {"role": "user", "parts": [{"text": "Run the tests."}]},
                {"role": "model", "parts": [{
                    "functionCall": {"name": "shell", "args": {"command": "cargo test"}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {
                        "name": "shell",
                        "response": {"result": CARGO, "exitCode": 101}
                    }
                }]}
            ],
            "systemInstruction": {"parts": [{"text": "Be terse."}]},
            "generationConfig": {"temperature": 0}
        });
        let (output, measurement) = gemini(input);

        let result = output["contents"][2]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("result is a string");
        assert!(result.len() < CARGO.len(), "tool output must shrink");
        assert!(!result.contains("Compiling proc-macro2"));
        assert!(result.contains("error[E0425]: cannot find value `missing` in this scope"));
        assert!(result.contains("test tests::test_div_zero ... FAILED"));
        assert!(result.contains("test result: FAILED. 5 passed; 1 failed"));
        assert!(result.contains("src/lib.rs:5:9"));
        assert!(result.contains("attempt to divide by zero"));

        // Structure and non-tool fields stay exactly as they were.
        assert_eq!(output["contents"][0]["parts"][0]["text"], "Run the tests.");
        assert_eq!(
            output["contents"][1]["parts"][0]["functionCall"]["args"]["command"],
            "cargo test"
        );
        assert_eq!(
            output["contents"][2]["parts"][0]["functionResponse"]["name"],
            "shell"
        );
        assert_eq!(
            output["contents"][2]["parts"][0]["functionResponse"]["response"]["exitCode"],
            101
        );
        assert_eq!(output["systemInstruction"]["parts"][0]["text"], "Be terse.");
        assert_eq!(output["generationConfig"]["temperature"], 0);
        assert_eq!(measurement.tool_outputs, 1);
    }

    #[test]
    fn compresses_nested_and_string_function_responses() {
        let input = json!({
            "contents": [
                {"role": "user", "parts": [{
                    "functionResponse": {
                        "name": "shell",
                        "response": {
                            "result": CARGO,
                            "nested": [{"log": CARGO}],
                            "count": 2,
                            "ok": true
                        }
                    }
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "read", "response": CARGO}
                }]}
            ]
        });
        let (output, measurement) = gemini(input);

        let nested = output["contents"][0]["parts"][0]["functionResponse"]["response"]["nested"][0]
            ["log"]
            .as_str()
            .expect("nested log is a string");
        let direct = output["contents"][1]["parts"][0]["functionResponse"]["response"]
            .as_str()
            .expect("direct response is a string");
        assert!(nested.len() < CARGO.len());
        assert!(nested.contains("error[E0425]"));
        assert!(direct.len() < CARGO.len());
        assert!(direct.contains("src/lib.rs:5:9"));
        assert_eq!(
            output["contents"][0]["parts"][0]["functionResponse"]["response"]["count"],
            2
        );
        assert_eq!(
            output["contents"][0]["parts"][0]["functionResponse"]["response"]["ok"],
            true
        );
        assert_eq!(measurement.tool_outputs, 3);
    }

    #[test]
    fn leaves_user_text_and_function_call_arguments_alone() {
        let input = json!({
            "contents": [
                {"role": "user", "parts": [{"text": CARGO}]},
                {"role": "model", "parts": [{
                    "functionCall": {"name": "shell", "args": {"command": CARGO}}
                }]}
            ]
        });
        assert_eq!(
            compress_request_body(
                "/v1beta/models/gemini-test:generateContent",
                &input.to_string()
            ),
            None
        );
    }

    #[test]
    fn ignores_other_paths_invalid_json_and_tiny_outputs() {
        let body = json!({
            "contents": [{"role": "user", "parts": [{
                "functionResponse": {"name": "shell", "response": {"result": CARGO}}
            }]}]
        })
        .to_string();
        assert_eq!(
            compress_request_body("/v1beta/models/gemini-test", &body),
            None
        );
        assert_eq!(
            compress_request_body("/v1beta/models/gemini-test:embedContent", &body),
            None
        );
        assert_eq!(
            compress_request_body("/v1beta/models/gemini-test:generateContent", "{not json"),
            None
        );

        let tiny = json!({
            "contents": [{"role": "user", "parts": [{
                "functionResponse": {"name": "shell", "response": {"result": "ok"}}
            }]}]
        })
        .to_string();
        assert_eq!(
            compress_request_body("/v1beta/models/gemini-test:generateContent", &tiny),
            None
        );
    }

    #[test]
    fn cache_boundary_protects_leading_contents() {
        let input = json!({
            "contents": [
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "shell", "response": {"result": CARGO}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "shell", "response": {"result": CARGO}}
                }]}
            ]
        });
        let cache = CacheConfig {
            protect_prefix_messages: 1,
            respect_cache_control: true,
        };
        let compressed = compress_request_body_with_prune(
            "/v1beta/models/gemini-test:generateContent",
            &input.to_string(),
            &PruneConfig::default(),
            &cache,
        )
        .expect("second response should shrink");
        let output: Value = serde_json::from_str(&compressed.text).expect("valid JSON");
        assert_eq!(
            output["contents"][0]["parts"][0]["functionResponse"]["response"]["result"],
            CARGO
        );
        assert!(
            output["contents"][1]["parts"][0]["functionResponse"]["response"]["result"]
                .as_str()
                .expect("result")
                .len()
                < CARGO.len()
        );
        assert_eq!(compressed.protected_messages, 1);
        assert_eq!(compressed.tool_outputs, 1);
    }

    #[test]
    fn extracts_model_labels_from_native_paths() {
        assert_eq!(
            model_from_path("/gemini/v1beta/models/gemini-2.5-pro:generateContent").as_deref(),
            Some("gemini-2.5-pro")
        );
        assert_eq!(
            model_from_path("/v1beta/models/Gemini-2.0-Flash:streamGenerateContent?alt=sse")
                .as_deref(),
            Some("gemini-2.0-flash")
        );
        assert_eq!(
            model_from_path("models/gemini-test:generateContent").as_deref(),
            Some("gemini-test")
        );
        assert_eq!(model_from_path("/v1beta/models/:generateContent"), None);
        assert_eq!(model_from_path("/v1beta/models/a/b:generateContent"), None);
        assert_eq!(model_from_path("/v1beta/openai/chat/completions"), None);
    }

    #[test]
    fn reports_measured_token_savings() {
        let input = json!({
            "contents": [{"role": "user", "parts": [{
                "functionResponse": {"name": "shell", "response": {"result": CARGO}}
            }]}]
        });
        let original = input.to_string();
        let compressed = compress_request_body(
            "/v1beta/models/gemini-test:streamGenerateContent",
            &original,
        )
        .expect("tool output should shrink");
        assert!(compressed.after_tokens < compressed.before_tokens);
        assert!(compressed.after_bytes < compressed.before_bytes);
        assert_eq!(compressed.before_bytes, original.len());
        assert_eq!(compressed.after_bytes, compressed.text.len());
        assert_eq!(compressed.tool_outputs, 1);
        assert!(compressed.text.len() < original.len());
    }

    fn layer2() -> PruneConfig {
        PruneConfig {
            enabled: true,
            dedup_reads: true,
            keep_recent_results: 1,
            min_prune_bytes: 256,
            min_dedup_bytes: 64,
            ..PruneConfig::default()
        }
    }

    fn compress_layer2(body: &Value, config: &PruneConfig, cache: &CacheConfig) -> BodyCompression {
        compress_request_body_with_prune(
            "/v1beta/models/gemini-test:generateContent",
            &body.to_string(),
            config,
            cache,
        )
        .expect("Gemini body should shrink")
    }

    #[test]
    fn layer2_prunes_old_responses_and_keeps_diagnostics() {
        let input = json!({
            "contents": [
                {"role": "user", "parts": [{"text": "Run the tests twice."}]},
                {"role": "user", "parts": [{
                    "functionResponse": {
                        "name": "shell",
                        "response": {"result": CARGO, "exitCode": 101}
                    }
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {
                        "name": "shell",
                        "response": {"result": CARGO, "exitCode": 101}
                    }
                }]}
            ]
        });
        let original = input.to_string();
        let compressed = compress_layer2(&input, &layer2(), &CacheConfig::default());
        let output: Value = serde_json::from_str(&compressed.text).expect("valid JSON");

        let old = output["contents"][1]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("pruned result");
        assert!(old.starts_with("[tokpress:"));
        assert!(old.contains("error[E0425]"));
        assert!(old.contains("test tests::test_div_zero ... FAILED"));
        assert!(old.contains("test result: FAILED"));
        assert!(old.contains("src/lib.rs:5:9"));
        assert!(old.contains("attempt to divide by zero"));
        assert!(!old.contains("Compiling proc-macro2"));

        // Structure and unrelated fields survive; the newest result is only
        // compressed by layer 1, never pruned.
        assert_eq!(
            output["contents"][0]["parts"][0]["text"],
            "Run the tests twice."
        );
        assert_eq!(
            output["contents"][1]["parts"][0]["functionResponse"]["response"]["exitCode"],
            101
        );
        let recent = output["contents"][2]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("recent result");
        assert!(
            !recent.contains("output pruned"),
            "the newest result is not pruned"
        );
        assert!(recent.contains("error[E0425]"));
        assert!(recent.len() < CARGO.len());

        assert_eq!(compressed.pruned_results, 1);
        assert_eq!(compressed.deduped_reads, 0);
        assert!(compressed.after_tokens < compressed.before_tokens);
        assert!(compressed.after_bytes < compressed.before_bytes);
        assert_eq!(compressed.before_bytes, original.len());
        assert_eq!(compressed.after_bytes, compressed.text.len());
    }

    #[test]
    fn layer2_dedups_repeated_reads_and_keeps_the_first_one() {
        let input = json!({
            "contents": [
                {"role": "model", "parts": [{
                    "functionCall": {"name": "read_file", "args": {"file_path": "src/lib.rs"}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "read_file", "response": READ}
                }]},
                {"role": "model", "parts": [{"text": "Read it again."}]},
                {"role": "model", "parts": [{
                    "functionCall": {"name": "read_file", "args": {"file_path": "./src/lib.rs"}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "read_file", "response": READ}
                }]}
            ]
        });
        let config = PruneConfig {
            keep_recent_results: 10,
            ..layer2()
        };
        let compressed = compress_layer2(&input, &config, &CacheConfig::default());
        let output: Value = serde_json::from_str(&compressed.text).expect("valid JSON");

        assert_eq!(
            output["contents"][1]["parts"][0]["functionResponse"]["response"],
            READ
        );
        let stub = output["contents"][4]["parts"][0]["functionResponse"]["response"]
            .as_str()
            .expect("dedup stub");
        assert!(stub.contains("already read above at message 2"));
        assert_eq!(output["contents"][2]["parts"][0]["text"], "Read it again.");
        assert_eq!(compressed.deduped_reads, 1);
        assert_eq!(compressed.pruned_results, 0);
        assert!(compressed.after_tokens < compressed.before_tokens);
    }

    #[test]
    fn layer2_is_off_by_default_and_respects_the_cache_boundary() {
        let input = json!({
            "contents": [
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "shell", "response": {"result": CARGO}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "shell", "response": {"result": CARGO}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "shell", "response": {"result": CARGO}}
                }]}
            ]
        });
        let plain = compress_layer2(&input, &PruneConfig::default(), &CacheConfig::default());
        assert_eq!(plain.pruned_results, 0);
        assert_eq!(plain.deduped_reads, 0);
        assert_eq!(plain.protected_messages, 0);

        let cache = CacheConfig {
            protect_prefix_messages: 1,
            respect_cache_control: true,
        };
        let guarded = compress_layer2(&input, &layer2(), &cache);
        let output: Value = serde_json::from_str(&guarded.text).expect("valid JSON");
        assert_eq!(
            output["contents"][0]["parts"][0]["functionResponse"]["response"]["result"], CARGO,
            "the cached prefix must stay byte-identical"
        );
        assert_eq!(guarded.protected_messages, 1);
        assert_eq!(guarded.pruned_results, 1);
    }

    #[test]
    fn layer2_prune_and_dedup_measured_savings() {
        // A short file read is worth deduplicating but too small to prune, so
        // this body exercises one of each layer-2 rewrite.
        let short_read = "const DATA: &str = \"alpha\";\n".repeat(6);
        let input = json!({
            "contents": [
                {"role": "model", "parts": [{
                    "functionCall": {"name": "read_file", "args": {"file_path": "src/lib.rs"}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "read_file", "response": short_read}
                }]},
                {"role": "model", "parts": [{
                    "functionCall": {"name": "read_file", "args": {"file_path": "src/lib.rs"}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "read_file", "response": short_read}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "shell", "response": {"result": CARGO}}
                }]},
                {"role": "user", "parts": [{
                    "functionResponse": {"name": "shell", "response": {"result": CARGO}}
                }]}
            ]
        });
        let original = input.to_string();
        let compressed = compress_layer2(&input, &layer2(), &CacheConfig::default());
        assert_eq!(compressed.pruned_results, 1);
        assert_eq!(compressed.deduped_reads, 1);
        let output: Value = serde_json::from_str(&compressed.text).expect("valid JSON");
        let pruned = output["contents"][4]["parts"][0]["functionResponse"]["response"]["result"]
            .as_str()
            .expect("pruned diagnostic stub");
        assert!(pruned.contains("error[E0425]"));
        assert!(pruned.contains("test result: FAILED"));
        assert!(pruned.contains("src/lib.rs:5:9"));
        // Measured with the real pipeline on this project-written body:
        // 1,169 -> 794 estimated tokens (-32.1%) and 4,676 -> 3,175 bytes
        // (-32.1%). A floor keeps future regressions visible.
        assert!(compressed.after_tokens * 10 <= compressed.before_tokens * 7);
        assert!(compressed.after_tokens < compressed.before_tokens);
        assert!(compressed.after_bytes < compressed.before_bytes);
        assert_eq!(compressed.before_bytes, original.len());
    }
}
