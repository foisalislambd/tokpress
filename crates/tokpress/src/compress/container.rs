//! Compressor for container build and image-transfer logs.
//!
//! `docker build`, BuildKit, `docker compose build`, `docker pull` and Podman
//! print a lot of transient progress: layer download/extract meters, waiting
//! layers that already exist, intermediate container/image IDs, internal
//! Dockerfile loading steps, cache-hit banners, BuildKit step timings and
//! export progress. On a large image this can be most of the tool result.
//!
//! Only that progress is removed. Everything a failure report or a follow-up
//! action needs is kept:
//!
//! * every `Step N/M : ...` / `STEP N/M: ...` instruction (the Dockerfile being
//!   executed), every `=> [name n/m] ...` compose step and every BuildKit
//!   command output line,
//! * `ERROR`, `failed to solve`, `exit code: 1`, compiler/test diagnostics,
//!   warnings and the source locations inside them,
//! * the final image references: `Successfully built`, `Successfully tagged`,
//!   `COMMIT`, `writing image`, `naming to`, `Digest:` and `Status:`.
//!
//! Removed lines are reported by a counted marker at the top of the output.
//! Detection needs a real container-tool marker plus at least two removable
//! progress lines, so an application log that merely mentions Docker is left
//! to the generic log compressor.

use super::{stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like container build or image-transfer output.
pub fn looks_like(text: &str) -> bool {
    let mut strong_marker = false;
    let mut noise = 0usize;

    for line in text.lines().take(4000) {
        let t = line.trim();
        if is_strong_marker(t) {
            strong_marker = true;
        }
        if is_noise(line) {
            noise += 1;
        }
    }

    strong_marker && noise >= 2
}

/// Compress container build/pull output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line) {
            omitted += 1;
            continue;
        }
        // Blank lines next to removed progress belong to the same run. Folding
        // them in keeps the output tight instead of preserving the blank line
        // that separated two progress groups.
        if line.trim().is_empty() && omitted > 0 {
            continue;
        }
        out.push(line.to_string());
    }

    let mut out = util::collapse_blank_lines(out);
    if options.collapse_repeats {
        out = util::collapse_repeats(out, 3);
    }
    // BuildKit interleaves one CACHED/DONE line between every Dockerfile
    // step, so an inline marker per run would cost as much as it saves. One
    // marker reports the total instead, and the retained steps show where the
    // output continues.
    if omitted > 0 {
        out.insert(0, util::omitted(omitted, "container progress line(s)"));
    }
    let joined = out.join("\n");

    // A build command can print a Python/Rust traceback. Apply the same
    // stack-frame cleanup as the other log compressors; user frames and
    // exception lines are still protected by that compressor.
    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// A container-tool marker strong enough that two progress lines confirm the
/// format. These strings do not normally appear in application logs.
fn is_strong_marker(t: &str) -> bool {
    t.starts_with("Sending build context to Docker daemon")
        || is_classic_step(t)
        || is_podman_step(t)
        || t.starts_with("Successfully built ")
        || t.starts_with("Successfully tagged ")
        || t.starts_with("[+] Building ")
        || t.starts_with("[+] Running ")
        || t.starts_with("Removing intermediate container ")
        || t.starts_with("Status: Downloaded newer image for ")
        || t.starts_with("Status: Image is up to date for ")
        || t.starts_with("The push refers to repository ")
        || t.starts_with("COMMIT ")
        || t.contains(": Pulling from ")
        || t.ends_with(": Pulling fs layer")
        || t.starts_with("=> ")
        || buildkit_body(t).is_some_and(|body| {
            body.starts_with("[internal] ")
                || body.starts_with("transferring ")
                || body.starts_with("resolve ")
        })
}

/// `Step 3/8 : RUN make` from the classic Docker builder.
fn is_classic_step(t: &str) -> bool {
    let Some(rest) = t.strip_prefix("Step ") else {
        return false;
    };
    let Some((fraction, instruction)) = rest.split_once(" : ") else {
        return false;
    };
    is_fraction(fraction) && !instruction.trim().is_empty()
}

/// `STEP 3/8: RUN make` from Podman/buildah.
fn is_podman_step(t: &str) -> bool {
    let Some(rest) = t.strip_prefix("STEP ") else {
        return false;
    };
    let Some((fraction, instruction)) = rest.split_once(':') else {
        return false;
    };
    is_fraction(fraction) && !instruction.trim().is_empty()
}

fn is_fraction(value: &str) -> bool {
    let Some((done, total)) = value.trim().split_once('/') else {
        return false;
    };
    !done.is_empty()
        && !total.is_empty()
        && done.bytes().all(|byte| byte.is_ascii_digit())
        && total.bytes().all(|byte| byte.is_ascii_digit())
}

/// Whether a line is transient container progress. Diagnostics always win,
/// except for Podman's `--> <image-id>` line: it starts like a Rust `-->`
/// diagnostic but the rest is a bare hex image ID, not a source location.
fn is_noise(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() {
        return false;
    }
    if is_podman_image_id(t) {
        return true;
    }
    if util::must_keep(line) {
        return false;
    }

    is_pull_noise(t)
        || is_classic_build_noise(t)
        || is_buildkit_noise(t)
        || is_compose_noise(t)
        || is_podman_noise(t)
}

/// Classic `docker pull` and registry push progress:
/// `a2abf6c4d29d: Waiting`, `...: Downloading [==> ] 1/2MB`,
/// `...: Pull complete`, `latest: Pulling from library/postgres`.
fn is_pull_noise(t: &str) -> bool {
    if t.contains(": Pulling from ") {
        return true;
    }
    let Some((id, status)) = t.split_once(": ") else {
        return false;
    };
    if !is_layer_id(id.trim()) {
        return false;
    }
    let first = status.split_whitespace().next().unwrap_or("");
    matches!(
        first,
        "Waiting"
            | "Downloading"
            | "Extracting"
            | "Verifying"
            | "Download"
            | "Pull"
            | "Pulling"
            | "Already"
            | "Layer"
            | "Pushed"
            | "Pushing"
            | "Preparing"
            | "Mounted"
            | "Retrying"
    )
}

/// Layer IDs in pull/push output are 12-character short IDs or full sha256
/// hex digests. Requiring lowercase hex keeps ordinary `key: value` logs out.
fn is_layer_id(id: &str) -> bool {
    matches!(id.len(), 12 | 64)
        && id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Intermediate image IDs printed by the classic builder and Podman.
fn is_short_image_id(value: &str) -> bool {
    matches!(value.len(), 12 | 64)
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn is_classic_build_noise(t: &str) -> bool {
    if t.starts_with("Sending build context to Docker daemon") {
        return true;
    }
    if t.starts_with("Removing intermediate container ") {
        return true;
    }
    let Some(rest) = t.strip_prefix("--->") else {
        return false;
    };
    let rest = rest.trim();
    rest == "Using cache" || rest.starts_with("Running in ") || is_short_image_id(rest)
}

/// Split `#12 [3/5] RUN make` into `[3/5] RUN make`. Returns `None` when the
/// line does not start with a BuildKit step number.
fn buildkit_body(t: &str) -> Option<&str> {
    let rest = t.strip_prefix('#')?;
    let (number, rest) = rest.split_once(' ')?;
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(rest.trim_start())
}

fn is_buildkit_noise(t: &str) -> bool {
    let Some(body) = buildkit_body(t) else {
        return false;
    };
    let body = body.trim();
    if body == "CACHED" || body.starts_with("CACHED ") {
        return true;
    }
    if body == "DONE" || body.starts_with("DONE ") {
        return true;
    }
    const PREFIXES: &[&str] = &[
        "[internal] ",
        "transferring ",
        "resolve ",
        "extracting ",
        "verifying ",
        "auth ",
        "exporting layers",
        "exporting manifest",
        "exporting config",
        "exporting attestation",
        "pushing ",
        "preparing ",
    ];
    PREFIXES.iter().any(|prefix| body.starts_with(prefix)) || body.starts_with("sha256:")
}

/// Compose/BuildKit summary lines, which use `=>` instead of `#N`.
fn is_compose_noise(t: &str) -> bool {
    let Some(rest) = t.strip_prefix("=>") else {
        return false;
    };
    // Both `=> [internal] ...` and `=> => transferring ...` occur.
    let body = rest.trim_start().strip_prefix("=>").unwrap_or(rest).trim();
    const PREFIXES: &[&str] = &[
        "[internal] ",
        "[auth] ",
        "transferring ",
        "preparing ",
        "CACHED ",
        "resolve ",
        "packing build context",
        "exporting layers",
        "exporting manifest",
        "exporting config",
    ];
    PREFIXES
        .iter()
        .any(|prefix| body.starts_with(prefix) || body == prefix.trim())
        || body.starts_with("sha256:")
}

fn is_podman_noise(t: &str) -> bool {
    t == "Getting image source signatures"
        || t == "Storing signatures"
        || t.starts_with("Copying blob ")
        || t.starts_with("Copying config ")
        || t.starts_with("Writing manifest to image destination")
}

/// Podman prints intermediate image IDs as `--> 4f2a1b0c9d8e`.
fn is_podman_image_id(t: &str) -> bool {
    t.strip_prefix("-->")
        .is_some_and(|rest| is_short_image_id(rest.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUILD: &str = include_str!("../../tests/fixtures/docker_build_output.txt");
    const BUILD_SUCCESS: &str = include_str!("../../tests/fixtures/docker_build_success.txt");
    const PULL: &str = include_str!("../../tests/fixtures/docker_pull_output.txt");

    #[test]
    fn detects_real_container_output() {
        assert!(looks_like(BUILD));
        assert!(looks_like(PULL));
    }

    #[test]
    fn generic_logs_are_not_container_output() {
        // An application log that happens to mention Docker.
        assert!(!looks_like("INFO docker socket connected\nINFO serving\n"));
        // Runtime compose logs are application output, not build progress.
        assert!(!looks_like(
            "app-1  | INFO ready\napp-1  | INFO listening on 3000\n"
        ));
        // One familiar-looking line is not enough.
        assert!(!looks_like("Step 1/2 : FROM alpine\nhello\nworld\n"));
        assert!(!looks_like("npm WARN optional dep failed\n"));
        assert!(!looks_like(
            "==> Downloading https://example.com\n==> Done\n"
        ));
    }

    #[test]
    fn buildkit_failure_keeps_diagnostics_and_drops_progress() {
        let out = compress(BUILD);
        // Internal loading, cache hits and step timings are gone.
        assert!(!out.contains("[internal] load build definition"));
        assert!(!out.contains("transferring dockerfile"));
        assert!(!out.contains("load metadata for"));
        assert!(!out.contains("resolve docker.io"));
        assert!(!out.contains("CACHED"));
        assert!(!out.contains("#4 DONE"));
        assert!(out.contains("container progress line(s) omitted"));

        // The Dockerfile steps and command output survive.
        assert!(out.contains("#3 [1/6] FROM docker.io/library/node:20-alpine"));
        assert!(out.contains("#6 [4/6] RUN npm ci --omit=dev"));
        assert!(out.contains("#7 [5/6] RUN npm run build"));
        assert!(out.contains("#6 0.412 npm WARN deprecated inflight@1.0.6"));
        // Every failure detail survives verbatim.
        assert!(out.contains(
            "src/server.ts(42,18): error TS2345: Argument of type 'string' is not assignable to parameter of type 'number'."
        ));
        assert!(out.contains("src/config.ts(8,5): warning TS6133"));
        assert!(out.contains(
            "ERROR: process \"/bin/sh -c npm run build\" did not complete successfully: exit code: 1"
        ));
        assert!(out.contains(
            "ERROR: failed to solve: process \"/bin/sh -c npm run build\" did not complete successfully: exit code: 1"
        ));
        assert!(out.len() < BUILD.len());
    }

    #[test]
    fn successful_build_keeps_steps_and_command_output() {
        assert!(looks_like(BUILD_SUCCESS));
        let out = compress(BUILD_SUCCESS);
        assert!(!out.contains("[internal]"));
        assert!(!out.contains("resolve docker.io"));
        assert!(!out.contains("CACHED"));
        assert!(!out.contains("transferring context"));
        assert!(!out.contains("exporting layers"));
        assert!(out.contains("#5 [deps 1/4] FROM docker.io/library/node:20-alpine"));
        assert!(out.contains("#11 [build 3/4] RUN npm run build"));
        assert!(out.contains("#11 2.104 built in 2.1s"));
        assert!(out.contains("#16 [runtime 4/4] EXPOSE 80"));
        assert!(out.contains("#17 writing image sha256:"));
        assert!(out.contains("#17 naming to docker.io/library/app:latest 0.0s done"));
        assert!(out.contains("container progress line(s) omitted"));
        // A typical successful build is mostly progress lines, so it should
        // shrink substantially.
        let before = crate::tokens::estimate(BUILD_SUCCESS);
        let after = crate::tokens::estimate(&out);
        assert!(
            after * 100 < before * 85,
            "only {} -> {} tokens",
            before,
            after
        );
    }

    #[test]
    fn pull_drops_layer_meters_and_keeps_digest_and_status() {
        let out = compress(PULL);
        assert!(!out.contains("Pulling fs layer"));
        assert!(!out.contains("Waiting"));
        assert!(!out.contains("Downloading ["));
        assert!(!out.contains("Extracting ["));
        assert!(!out.contains("Verifying Checksum"));
        assert!(!out.contains("Pull complete"));
        assert!(!out.contains("Already exists"));
        assert!(out.contains("container progress line(s) omitted"));
        // The data needed to pin the image survives.
        assert!(out.contains("Digest: sha256:"));
        assert!(out.contains("Status: Downloaded newer image for postgres:latest"));
        assert!(out.contains("docker.io/library/postgres:latest"));
        assert!(out.len() < PULL.len());
    }

    #[test]
    fn classic_builder_keeps_steps_warnings_and_image_tags() {
        let input = "\
Sending build context to Docker daemon  2.048kB
Step 1/4 : FROM node:20-alpine
 ---> 8f3a2b1c9d0e
Step 2/4 : WORKDIR /app
 ---> Using cache
 ---> 1a2b3c4d5e6f
Step 3/4 : RUN npm ci --omit=dev
 ---> Running in 9f8e7d6c5b4a
npm WARN deprecated inflight@1.0.6: This module is not supported, and leaks memory.
added 84 packages, and audited 85 packages in 2s
Removing intermediate container 9f8e7d6c5b4a
 ---> 0a1b2c3d4e5f
Step 4/4 : CMD [\"node\", \"server.js\"]
 ---> Running in 6f5e4d3c2b1a
Removing intermediate container 6f5e4d3c2b1a
 ---> 7a8b9c0d1e2f
Successfully built 7a8b9c0d1e2f
Successfully tagged app:latest
";
        assert!(looks_like(input));
        let out = compress(input);
        assert!(!out.contains("Sending build context"));
        assert!(!out.contains("---> 8f3a2b1c9d0e"));
        assert!(!out.contains("Using cache"));
        assert!(!out.contains("Running in"));
        assert!(!out.contains("Removing intermediate container"));
        assert!(out.contains("Step 1/4 : FROM node:20-alpine"));
        assert!(out.contains("Step 3/4 : RUN npm ci --omit=dev"));
        assert!(out.contains("Step 4/4 : CMD [\"node\", \"server.js\"]"));
        assert!(out.contains(
            "npm WARN deprecated inflight@1.0.6: This module is not supported, and leaks memory."
        ));
        assert!(out.contains("added 84 packages, and audited 85 packages in 2s"));
        assert!(out.contains("Successfully built 7a8b9c0d1e2f"));
        assert!(out.contains("Successfully tagged app:latest"));
    }

    #[test]
    fn compose_build_failure_keeps_error_and_drops_export_noise() {
        let input = "\
[+] Building 18.4s (11/12) FINISHED
 => [internal] load build definition from Dockerfile
 => => transferring dockerfile: 384B
 => [internal] load metadata for docker.io/library/node:20
 => [app 1/4] FROM docker.io/library/node:20
 => CACHED [app 2/4] WORKDIR /app
 => [app 3/4] COPY . .
 => => transferring context: 2.1MB
 => [app 4/4] RUN npm run build
 => => sha256:3f2a1b 12.4MB / 12.4MB
 => ERROR [app 4/4] RUN npm run build
------
 > [app 4/4] RUN npm run build:
0.842 src/app.ts(12,7): error TS2322: Type 'string' is not assignable to type 'number'.
------
failed to solve: process \"/bin/sh -c npm run build\" did not complete successfully: exit code: 1
";
        assert!(looks_like(input));
        let out = compress(input);
        assert!(!out.contains("load build definition"));
        assert!(!out.contains("transferring context"));
        assert!(!out.contains("CACHED [app 2/4]"));
        assert!(!out.contains("sha256:3f2a1b"));
        assert!(out.contains("[+] Building 18.4s (11/12) FINISHED"));
        assert!(out.contains("=> [app 4/4] RUN npm run build"));
        assert!(out.contains("=> ERROR [app 4/4] RUN npm run build"));
        assert!(out.contains(
            "0.842 src/app.ts(12,7): error TS2322: Type 'string' is not assignable to type 'number'."
        ));
        assert!(out.contains(
            "failed to solve: process \"/bin/sh -c npm run build\" did not complete successfully: exit code: 1"
        ));
    }

    #[test]
    fn podman_and_push_progress_is_removed() {
        let input = "\
STEP 1/3: FROM alpine:3.20
--> 4f2a1b0c9d8e
STEP 2/3: COPY app /app
--> 8e7d6c5b4a3f
STEP 3/3: RUN /app --check
app: configuration ok
COMMIT localhost/app:latest
Getting image source signatures
Copying blob 3f2a1b0c9d8e done
Copying config 5b4a3f2e1d0c done
Writing manifest to image destination
Storing signatures
--> 9a8b7c6d5e4f
The push refers to repository [docker.io/library/app]
1a2b3c4d5e6f: Preparing
2b3c4d5e6f7a: Pushed
app: digest: sha256:abcdef0123456789 size: 1420
";
        assert!(looks_like(input));
        let out = compress(input);
        assert!(!out.contains("--> 4f2a1b0c9d8e"));
        assert!(!out.contains("Getting image source signatures"));
        assert!(!out.contains("Copying blob"));
        assert!(!out.contains("Writing manifest"));
        assert!(!out.contains("Storing signatures"));
        assert!(!out.contains("Preparing"));
        // Per-layer push status is progress; the digest line below proves the
        // push finished and pins the image.
        assert!(!out.contains("2b3c4d5e6f7a: Pushed"));
        assert!(out.contains("STEP 1/3: FROM alpine:3.20"));
        assert!(out.contains("STEP 3/3: RUN /app --check"));
        assert!(out.contains("app: configuration ok"));
        assert!(out.contains("COMMIT localhost/app:latest"));
        assert!(out.contains("app: digest: sha256:abcdef0123456789 size: 1420"));
    }

    #[test]
    fn standalone_push_log_is_detected_and_keeps_the_digest() {
        let input = "\
The push refers to repository [docker.io/library/app]
1a2b3c4d5e6f: Preparing
1a2b3c4d5e6f: Waiting
2b3c4d5e6f7a: Layer already exists
3c4d5e6f7a8b: Pushed
app: digest: sha256:abcdef0123456789 size: 1420
";
        assert!(looks_like(input));
        let out = compress(input);
        assert!(!out.contains("Preparing"));
        assert!(!out.contains("Waiting"));
        assert!(!out.contains("Layer already exists"));
        assert!(!out.contains(": Pushed"));
        assert!(out.contains("The push refers to repository [docker.io/library/app]"));
        assert!(out.contains("app: digest: sha256:abcdef0123456789 size: 1420"));
    }

    #[test]
    fn unknown_text_is_returned_unchanged() {
        let input = "hello\nworld\n";
        assert_eq!(compress(input), input);
        assert_eq!(compress(""), "");
    }

    #[test]
    fn repeat_collapsing_can_be_disabled() {
        let input = "\
a2abf6c4d29d: Waiting
7d2b0f0e1c2d: Waiting
latest: Pulling from library/postgres
Digest: sha256:abc
Digest: sha256:abc
Digest: sha256:abc
";
        let out = compress_with_options(
            input,
            &Options {
                collapse_repeats: false,
                ..Options::default()
            },
        );
        assert!(!out.contains("Waiting"));
        assert_eq!(out.matches("Digest: sha256:abc").count(), 3);
    }

    #[test]
    fn fixtures_never_grow_in_tokens_or_bytes() {
        for fixture in [BUILD, BUILD_SUCCESS, PULL] {
            let out = compress(fixture);
            assert!(crate::tokens::estimate(&out) < crate::tokens::estimate(fixture));
            assert!(out.len() < fixture.len());
        }
    }
}
