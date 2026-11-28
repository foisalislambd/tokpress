//! Compressor for `kubectl` output (rollouts, apply, describe and port-forward).
//!
//! A `kubectl rollout status` prints one `Waiting for ...` line every few
//! seconds, `kubectl apply` prints an `unchanged` line for every object that
//! needs no write, `kubectl describe` prints a normal lifecycle event for every
//! container step, and `kubectl port-forward` prints a line for every connection.
//! None of that explains the result, and a single command can print hundreds of
//! such lines.
//!
//! Only that transient progress is removed. Everything needed to understand or
//! fix the result is kept verbatim:
//!
//! * `created` / `configured` / `deleted` object outcomes and rollout success
//!   summaries,
//! * every `Warning` event (including `BackOff`, `Unhealthy` and `FailedMount`),
//!   probe failures, `kubelet` log lines with `file:line` locations, container
//!   state/reason, exit codes and `Conditions:` rows,
//! * `Error from server (...)` blocks and their detail lines,
//! * the local `Forwarding from ...` address of a port-forward session.
//!
//! Detection needs a real kubectl marker plus at least two removable progress
//! lines, so an application log that merely mentions Kubernetes stays with the
//! generic log compressor. A counted marker at the top reports the total number
//! of removed lines.

use super::{log, stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like `kubectl` output.
pub fn looks_like(text: &str) -> bool {
    let mut strong_marker = false;
    let mut events_header = false;
    let mut describe_header = false;
    let mut noise = 0usize;

    for line in text.lines().take(4000) {
        let t = line.trim();
        if is_strong_marker(t) {
            strong_marker = true;
        }
        if t == "Events:" {
            events_header = true;
        }
        if t.starts_with("Name:") || t.starts_with("Conditions:") {
            describe_header = true;
        }
        if is_noise(line, true) {
            noise += 1;
        }
    }

    // `Events:` alone is too common in application logs; require another
    // describe table marker before treating it as `kubectl describe` output.
    (strong_marker || (events_header && describe_header)) && noise >= 2
}

/// Compress kubectl output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line, options.drop_kubernetes_progress) {
            omitted += 1;
            continue;
        }
        // Blank lines around removed progress belong to the same run: folding
        // them in avoids leaving a gap where the progress block used to be.
        if line.trim().is_empty() && omitted > 0 {
            continue;
        }
        out.push(line.to_string());
    }

    let mut out = util::collapse_blank_lines(out);
    if options.collapse_repeats {
        out = util::collapse_repeats(out, 3);
    }
    if omitted > 0 {
        out.insert(0, util::omitted(omitted, "kubernetes progress line(s)"));
    }
    let joined = out.join("\n");

    // A controller crash can print a Go panic inside kubectl output. Reuse the
    // stack-frame cleanup; user frames and source locations survive.
    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// A tool marker strong enough that two progress lines confirm the format.
fn is_strong_marker(t: &str) -> bool {
    (t.starts_with("Waiting for ") && t.contains("rollout to finish:"))
        || t.ends_with(" successfully rolled out")
        || (t.starts_with("Forwarding from ") && t.contains(" -> "))
        || resource_outcome(t).is_some()
        || (t.starts_with("NAME ") && t.contains("READY") && t.contains("STATUS"))
}

/// `kind/name created|configured|unchanged|deleted` from apply/delete output.
fn resource_outcome(t: &str) -> Option<(&str, &str)> {
    let (kind, rest) = t.split_once('/')?;
    if kind.is_empty() || kind.chars().any(char::is_whitespace) {
        return None;
    }
    let (name, outcome) = rest.split_once(' ')?;
    if name.is_empty()
        || name.chars().any(char::is_whitespace)
        || !matches!(
            outcome.trim(),
            "created" | "configured" | "unchanged" | "deleted"
        )
    {
        return None;
    }
    Some((kind, outcome.trim()))
}

/// Lines that carry result information even though they share a prefix with
/// removable progress. Diagnostics always win over the progress patterns.
fn must_keep_kubernetes(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("Warning ")
        || t.contains("  Warning  ")
        || t.starts_with("Forwarding from ")
        || t.starts_with("Events:")
        || t.starts_with("Conditions:")
        || t.starts_with("Type ")
        || t.starts_with("Name:")
        || t.starts_with("Namespace:")
        || t.starts_with("Node:")
}

/// Whether a line is transient rollout/apply/describe/port-forward progress
/// that can be replaced by the counted marker.
fn is_noise(line: &str, drop_progress: bool) -> bool {
    if !drop_progress || util::must_keep(line) || must_keep_kubernetes(line) {
        return false;
    }
    let t = line.trim_start().trim_end();
    if t.is_empty() {
        return false;
    }

    is_wait_noise(t)
        || matches!(resource_outcome(t), Some((_, "unchanged")))
        || is_lifecycle_event(t)
        || is_connection_noise(t)
        || log::is_progress_noise(line)
}

/// `Waiting for ... rollout to finish: ...` timers printed by rollout status.
fn is_wait_noise(t: &str) -> bool {
    t.starts_with("Waiting for ")
        && (t.contains("rollout to finish:")
            || t.ends_with("...")
            || t.contains(" replicas are available"))
}

/// Normal container lifecycle events from `kubectl describe`. An event with a
/// different reason (`BackOff`, `Unhealthy`, `FailedMount`, ...) is kept, as is
/// every `Warning` row via [`must_keep_kubernetes`].
fn is_lifecycle_event(t: &str) -> bool {
    if !t.contains("  ") || !(t.contains("kubelet") || t.contains("default-scheduler")) {
        return false;
    }
    let mut words = t.split_whitespace();
    while let Some(word) = words.next() {
        if word == "Normal" {
            return matches!(
                words.next(),
                Some("Scheduled" | "Pulling" | "Pulled" | "Created" | "Started")
            );
        }
    }
    false
}

/// Repeated `Handling connection for <port>` rows from `kubectl port-forward`.
fn is_connection_noise(t: &str) -> bool {
    let Some(port) = t.strip_prefix("Handling connection for ") else {
        return false;
    };
    !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tokens;

    const ROLLOUT: &str = include_str!("../../tests/fixtures/kubectl_rollout_output.txt");
    const APPLY: &str = include_str!("../../tests/fixtures/kubectl_apply_failure.txt");
    const DESCRIBE: &str = include_str!("../../tests/fixtures/kubectl_describe_failure.txt");
    const PORTFORWARD: &str = include_str!("../../tests/fixtures/kubectl_portforward_output.txt");

    #[test]
    fn detects_kubectl_output_formats() {
        assert!(looks_like(ROLLOUT));
        assert!(looks_like(APPLY));
        assert!(looks_like(DESCRIBE));
        assert!(looks_like(PORTFORWARD));
    }

    #[test]
    fn application_logs_that_mention_kubernetes_are_not_reclassified() {
        let input = "\
INFO deploying via kubernetes
INFO kubectl apply finished
INFO server started
";
        assert!(!looks_like(input));
        let events = "\
INFO normal scheduled event received
Normal Scheduled something happened
Events:
";
        assert!(!looks_like(events));
    }

    #[test]
    fn rollout_drops_wait_timers_and_keeps_success_summaries() {
        let out = compress(ROLLOUT);
        assert!(out.contains("kubernetes progress line(s) omitted"));
        assert!(!out.contains("Waiting for deployment"));
        assert!(!out.contains("Waiting for statefulset"));
        assert!(out.contains("deployment \"web\" successfully rolled out"));
        assert!(out.contains("statefulset \"postgres\" successfully rolled out"));
        assert!(out.len() < ROLLOUT.len());
    }

    #[test]
    fn apply_drops_unchanged_objects_and_keeps_changes_and_conflicts() {
        let out = compress(APPLY);
        assert!(out.contains("kubernetes progress line(s) omitted"));
        assert!(!out.contains("deployment.apps/web unchanged"));
        assert!(!out.contains("configmap/app-config unchanged"));
        assert!(out.contains("deployment.apps/api configured"));
        assert!(out.contains("service/api created"));
        assert!(out.contains("Error from server (Conflict): error when applying patch:"));
        assert!(out.contains("error: Apply failed with 1 conflict"));
        assert!(out.contains("  at spec.template.spec.containers[name=\"api\"].image"));
        assert!(out.contains("The Deployment \"api\" is invalid"));
        assert!(out.len() < APPLY.len());
    }

    #[test]
    fn describe_keeps_every_warning_probe_failure_and_location() {
        let out = compress(DESCRIBE);
        assert!(out.contains("kubernetes progress line(s) omitted"));
        assert!(!out.contains("Successfully assigned default/web"));
        assert!(!out.contains("Pulling image \"registry.example.com/web:1.4\""));
        assert!(!out.contains("Created container web"));
        assert!(out.contains("Name:         web-7d9f8c6b4-x2kqp"));
        assert!(out.contains("Conditions:"));
        assert!(out.contains("Ready          False"));
        assert!(out.contains("Reason:         CrashLoopBackOff"));
        assert!(out.contains("Exit Code:    1"));
        assert!(out.contains("Warning  BackOff"));
        assert!(out.contains("Warning  Unhealthy"));
        assert!(out.contains("Warning  FailedMount"));
        assert!(out.contains("configmap \"app-config\" not found"));
        assert!(out.contains("prober.go:121"));
        assert!(out.contains("connection refused"));
        assert!(out.len() < DESCRIBE.len());
    }

    #[test]
    fn portforward_keeps_the_listening_address_and_the_error() {
        let out = compress(PORTFORWARD);
        assert!(out.contains("kubernetes progress line(s) omitted"));
        assert!(!out.contains("Handling connection for 18080"));
        assert!(out.contains("Forwarding from 127.0.0.1:18080 -> 8080"));
        assert!(out.contains("error: lost connection to pod"));
        assert!(out.len() < PORTFORWARD.len());
    }

    #[test]
    fn a_failing_wait_line_is_never_removed() {
        let input = "\
Waiting for deployment \"web\" rollout to finish: 1 of 3 updated replicas are available...
error: timed out waiting for the condition on deployments/web
";
        let out = compress(input);
        assert!(!out.contains("Waiting for deployment"));
        assert!(out.contains("error: timed out waiting for the condition"));
    }

    #[test]
    fn non_normal_events_are_never_removed() {
        let input = "\
Name: probe
Events:
  Type     Reason      Age   From     Message
  Normal   Created     2m    kubelet  Created container web
  Warning  Unhealthy   1m    kubelet  Liveness probe failed
";
        let out = compress(input);
        assert!(!out.contains("Normal   Created"));
        assert!(out.contains("Warning  Unhealthy"));
        assert!(out.contains("Liveness probe failed"));
        assert!(out.contains("kubernetes progress line(s) omitted"));
    }

    #[test]
    fn the_lossy_step_can_be_disabled() {
        let options = Options {
            drop_kubernetes_progress: false,
            collapse_repeats: false,
            ..Options::default()
        };
        for fixture in [ROLLOUT, APPLY, DESCRIBE, PORTFORWARD] {
            let out = compress_with_options(fixture, &options);
            assert!(
                !out.contains("omitted"),
                "fixture changed with the step off"
            );
            assert!(
                out.contains("Waiting for")
                    || out.contains("unchanged")
                    || out.contains("Normal")
                    || out.contains("Handling connection")
            );
        }
    }

    #[test]
    fn never_grows_and_keeps_diagnostics() {
        for input in [ROLLOUT, APPLY, DESCRIBE, PORTFORWARD] {
            let out = compress(input);
            assert!(out.len() < input.len());
            assert!(tokens::estimate_with(&out, 4) < tokens::estimate_with(input, 4));
        }
    }
}
