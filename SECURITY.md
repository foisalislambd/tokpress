# Security policy

## Supported versions

The latest release published on the
[GitHub releases page](https://github.com/foisalislambd/tokpress/releases)
is the supported version. Please upgrade before reporting a defect that may
already have been fixed.

## Reporting a vulnerability

**Do not open a public issue, pull request or discussion for a security
vulnerability.**

Report it privately with
[GitHub Security Advisories](https://github.com/foisalislambd/tokpress/security/advisories/new).
There is no personal or public reporting email.

Please include:

- a description of the issue and its impact
- the tokpress version (or commit) you tested
- steps or a proof of concept that stay within the project's intended use
- whether you are aware of any public disclosure already

You should receive an acknowledgement within a few days. We will keep you
informed of the fix and of when it is safe to discuss the issue publicly.
Please give us a reasonable window to ship a fix before any disclosure.

## Scope

In scope: the `tokpress` binary and library, the local proxy, setup/wrap/transparent
mode, the npm launcher, the Python SDK, the install scripts and the release
workflow as they exist in this repository.

Out of scope: denial of service against a machine you do not operate, and
reports that only show a client can reach a proxy that was deliberately bound
to a non-loopback address (the proxy has no authentication; this is documented).

tokpress forwards API keys to the configured upstream and must never log, store
or echo them. A report that a key or request body appears in logs, the stats
store, `tokpress doctor` output or a crash message is in scope.
