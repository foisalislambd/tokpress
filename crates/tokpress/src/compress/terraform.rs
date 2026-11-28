//! Compressor for Terraform / OpenTofu init, plan and apply output.
//!
//! A cold `terraform plan` or `apply` spends most of its lines on transient
//! state: provider discovery and downloads, `Reading...` / `Refreshing state...`
//! lines for every data source and resource, and per-resource `Still creating...`
//! timers. None of that explains the result of the command, and a single plan
//! can print hundreds of such lines.
//!
//! Only that transient progress is removed. Everything needed to understand or
//! fix the result is kept verbatim:
//!
//! * the plan itself: every `# resource will ...` comment, `+ create`,
//!   `~ update in-place`, resource block and attribute change (including
//!   `# forces replacement`),
//! * every `Error:` / `Warning:` block, its `on file.tf line N:` location, source
//!   excerpt, box-drawing context and provider-resolution failure,
//! * `Plan:`, `Apply complete!`, `Destroy complete!`, `No changes.` and
//!   `Outputs:` summaries,
//! * a failed apply that contains a provider panic keeps the same stack-frame
//!   cleanup as the other log compressors.
//!
//! Detection needs a real Terraform/OpenTofu marker plus at least two removable
//! progress lines, so an application log that merely mentions Terraform stays
//! with the generic log compressor. A counted marker at the top reports the
//! total number of removed lines, because these lines are interleaved with the
//! retained plan.

use super::{log, stacktrace, util, Options};

#[cfg(test)]
fn compress(text: &str) -> String {
    compress_with_options(text, &Options::default())
}

/// Whether `text` looks like Terraform or OpenTofu output.
pub fn looks_like(text: &str) -> bool {
    let mut strong_marker = false;
    let mut noise = 0usize;

    for line in text.lines().take(4000) {
        let t = line.trim();
        if is_strong_marker(t) {
            strong_marker = true;
        }
        if is_noise(line, true) {
            noise += 1;
        }
    }

    strong_marker && noise >= 2
}

/// Compress Terraform/OpenTofu output using the selected lossy filters.
pub fn compress_with_options(text: &str, options: &Options) -> String {
    let normalized = util::normalize_carriage_returns(text);
    let mut out: Vec<String> = Vec::with_capacity(normalized.lines().count());
    let mut omitted = 0usize;

    for line in normalized.split('\n') {
        if is_noise(line, options.drop_terraform_progress) {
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
        out.insert(0, util::omitted(omitted, "terraform progress line(s)"));
    }
    let joined = out.join("\n");

    // A provider crash can print a Go panic inside an otherwise normal apply.
    // Reuse the stack-frame cleanup; user frames and source locations survive.
    if stacktrace::looks_like(&joined) {
        stacktrace::compress_with_options(&joined, options)
    } else {
        joined
    }
}

/// A tool marker strong enough that two progress lines confirm the format.
/// These phrases are printed by Terraform/OpenTofu itself, not by applications.
fn is_strong_marker(t: &str) -> bool {
    t.starts_with("Initializing the backend...")
        || t.starts_with("Initializing provider plugins...")
        || t.starts_with("Terraform has been successfully initialized!")
        || t.starts_with("OpenTofu has been successfully initialized!")
        || t.starts_with("Terraform will perform the following actions:")
        || t.starts_with("OpenTofu will perform the following actions:")
        || t.starts_with("Plan: ")
        || t.starts_with("Apply complete!")
        || t.starts_with("Destroy complete!")
        || t.starts_with("No changes.")
        || t.starts_with("Terraform v")
        || t.starts_with("OpenTofu v")
}

/// Summaries and diagnostic context that contain no generic error word but must
/// still survive verbatim.
fn must_keep_terraform_line(line: &str) -> bool {
    let t = line.trim_start();
    is_strong_marker(t)
        || t.starts_with("╷")
        || t.starts_with("╵")
        || t.starts_with("│")
        || t.starts_with("Outputs:")
        || t.starts_with("Changes to Outputs:")
        || t.starts_with("  on ")
        || t.starts_with("Terraform used the selected providers")
}

/// Whether a line is transient init/resource progress that can be replaced by
/// the counted marker. Diagnostics always win over the progress patterns.
fn is_noise(line: &str, drop_progress: bool) -> bool {
    if !drop_progress || util::must_keep(line) || must_keep_terraform_line(line) {
        return false;
    }
    let t = line.trim_start();
    if t.is_empty() {
        return false;
    }

    is_init_noise(t) || is_lifecycle_noise(t) || log::is_progress_noise(line)
}

/// Provider discovery, download and installation lines from `init`, plus the
/// explanatory lock-file paragraph that follows them.
fn is_init_noise(t: &str) -> bool {
    t.starts_with("- Finding ")
        || t.starts_with("- Installing ")
        || t.starts_with("- Installed ")
        || t.starts_with("- Reusing previous version of ")
        || t.starts_with("- Using previously-installed ")
        || t.starts_with("- Downloading ")
        || t.starts_with("- Downloaded ")
        || t.starts_with("- Checking provider checksums ")
        || t.starts_with("Terraform has created a lock file ")
        || t.starts_with("OpenTofu has created a lock file ")
        || (t.starts_with("Fetching ") && t.contains("module"))
        || (t.starts_with("Downloading ") && t.contains("module"))
}

/// Per-resource state and wait timers printed during plan and apply. The
/// resource name on the left is not needed: the final result and every error
/// below it are kept, and a failing resource line contains an error word and is
/// protected by `util::must_keep` before this check.
fn is_lifecycle_noise(t: &str) -> bool {
    let Some((_, tail)) = t.rsplit_once(": ") else {
        return false;
    };
    tail == "Reading..."
        || tail == "Creating..."
        || tail == "Destroying..."
        || tail == "Modifying..."
        || tail.starts_with("Refreshing state...")
        || tail.starts_with("Still creating...")
        || tail.starts_with("Creation complete after")
        || tail.starts_with("Still destroying...")
        || tail.starts_with("Destruction complete after")
        || tail.starts_with("Still modifying...")
        || tail.starts_with("Modifications complete after")
        || tail.starts_with("Still reading...")
        || tail.starts_with("Read complete after")
        || tail.starts_with("Still importing...")
        || tail.starts_with("Import complete after")
}

#[cfg(test)]
mod tests {
    use super::*;

    const INIT: &str = include_str!("../../tests/fixtures/terraform_init_output.txt");
    const PLAN: &str = include_str!("../../tests/fixtures/terraform_plan_output.txt");
    const FAILURE: &str = include_str!("../../tests/fixtures/terraform_plan_failure.txt");
    const APPLY: &str = include_str!("../../tests/fixtures/terraform_apply_output.txt");

    #[test]
    fn detects_terraform_init_plan_and_apply_output() {
        assert!(looks_like(INIT));
        assert!(looks_like(PLAN));
        assert!(looks_like(FAILURE));
        assert!(looks_like(APPLY));
    }

    #[test]
    fn application_logs_that_mention_terraform_are_not_reclassified() {
        let log = "\
INFO deploying with terraform
INFO terraform plan finished in the background
INFO server started
";
        assert!(!looks_like(log));
    }

    #[test]
    fn init_drops_provider_downloads_and_keeps_the_success_summary() {
        let out = compress(INIT);
        assert!(out.contains("terraform progress line(s) omitted"));
        assert!(!out.contains("- Finding hashicorp/aws"));
        assert!(!out.contains("- Installing hashicorp/aws"));
        assert!(!out.contains("- Installed hashicorp/aws"));
        assert!(!out.contains("Terraform has created a lock file"));
        assert!(out.contains("Initializing the backend..."));
        assert!(out.contains("Initializing provider plugins..."));
        assert!(out.contains("Terraform has been successfully initialized!"));
        assert!(out.len() < INIT.len());
    }

    #[test]
    fn plan_drops_refresh_noise_and_keeps_every_resource_change() {
        let out = compress(PLAN);
        assert!(out.contains("terraform progress line(s) omitted"));
        assert!(!out.contains("data.aws_caller_identity.current: Reading..."));
        assert!(!out.contains("aws_instance.web: Refreshing state..."));
        assert!(!out.contains("data.aws_ami.ubuntu: Read complete after"));
        assert!(out.contains("Terraform will perform the following actions:"));
        assert!(out.contains("# aws_instance.web will be updated in-place"));
        assert!(out.contains("~ instance_type = \"t3.micro\" -> \"t3.small\" # forces replacement"));
        assert!(out.contains("# aws_s3_bucket.assets will be created"));
        assert!(out.contains("+ bucket = \"my-assets-bucket\""));
        assert!(out.contains("Plan: 1 to add, 1 to change, 0 to destroy."));
        assert!(out.len() < PLAN.len());
    }

    #[test]
    fn failure_keeps_error_blocks_locations_and_source_excerpts() {
        let out = compress(FAILURE);
        assert!(out.contains("│ Error: Invalid value for variable"));
        assert!(out.contains("│   on variables.tf line 7, in variable \"instance_type\":"));
        assert!(out.contains("│    7:   default = \"t3.micro\""));
        assert!(
            out.contains("│ The variable instance_type must be one of \"t3.micro\", \"t3.small\".")
        );
        assert!(out.contains("Error: Failed to query available provider packages"));
        assert!(out.contains("Could not retrieve the list of versions available"));
        assert!(out.contains("  on main.tf line 12, in terraform {"));
        assert!(out.contains("  12:   required_providers {"));
        assert!(out.contains("Plan: 1 to add, 0 to change, 1 to destroy."));
        assert!(!out.contains("aws_instance.web: Refreshing state..."));
        assert!(out.len() < FAILURE.len());
    }

    #[test]
    fn apply_keeps_the_result_and_outputs_but_drops_wait_timers() {
        let out = compress(APPLY);
        assert!(out.contains("terraform progress line(s) omitted"));
        assert!(!out.contains("Still creating..."));
        assert!(!out.contains("Creation complete after"));
        assert!(out.contains("Apply complete! Resources: 3 added, 0 changed, 0 destroyed."));
        assert!(out.contains("Outputs:"));
        assert!(out.contains("instance_ip = \"203.0.113.10\""));
        assert!(out.len() < APPLY.len());
    }

    #[test]
    fn opentofu_output_is_recognised() {
        let input = "\
OpenTofu v1.7.0
data.aws_ami.ubuntu: Reading...
data.aws_ami.ubuntu: Read complete after 1s [id=ami-0abc123]
OpenTofu will perform the following actions:

No changes. Your infrastructure matches the configuration.
";
        assert!(looks_like(input));
        let out = compress(input);
        assert!(!out.contains("data.aws_ami.ubuntu: Reading..."));
        assert!(out.contains("OpenTofu will perform the following actions:"));
        assert!(out.contains("No changes. Your infrastructure matches the configuration."));
    }

    #[test]
    fn a_failing_resource_line_is_never_removed() {
        let input = "\
aws_instance.web: Creating...
aws_instance.web: Still creating... [10s elapsed]
aws_instance.web: Error creating instance: InvalidParameterValue
  on main.tf line 12, in resource \"aws_instance\" \"web\":
  12:   instance_type = var.instance_type
Apply complete! Resources: 0 added, 0 changed, 0 destroyed.
";
        let out = compress(input);
        assert!(!out.contains("Still creating..."));
        assert!(out.contains("aws_instance.web: Error creating instance: InvalidParameterValue"));
        assert!(out.contains("on main.tf line 12"));
        assert!(out.contains("12:   instance_type = var.instance_type"));
    }

    #[test]
    fn the_lossy_step_can_be_disabled() {
        let options = Options {
            drop_terraform_progress: false,
            ..Options::default()
        };
        let out = compress_with_options(APPLY, &options);
        assert_eq!(out, APPLY);
        assert!(!out.contains("omitted"));
    }

    #[test]
    fn never_grows_and_keeps_diagnostics() {
        for input in [INIT, PLAN, FAILURE, APPLY] {
            let out = compress(input);
            assert!(out.len() < input.len());
            assert!(out.contains("terraform progress line(s) omitted"));
        }
    }
}
