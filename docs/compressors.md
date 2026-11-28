<p align="center">
  <a href="../README.md">
    <picture>
      <source media="(prefers-color-scheme: dark)" srcset="../assets/logo-wordmark-dark.png">
      <img src="../assets/logo-wordmark.png" alt="tokpress" width="320">
    </picture>
  </a>
</p>

# Compressors and the `trim` CLI

Every layer-1 compressor, what it keeps and what it removes. Back to the [README](../README.md).


```sh
# Compress whatever a tool printed. Auto-detects cargo output, pytest / go test /
# Jest reports, npm / pip / Yarn / pnpm install logs, Docker/BuildKit/Podman
# build and image-transfer logs, Gradle / Maven / sbt build logs, CMake / Ninja /
# Meson / MSVC native build logs, Terraform / OpenTofu init/plan/apply logs,
# kubectl rollout/apply/describe/port-forward
# logs, Vite / webpack / Next.js / Rollup / Astro / Nuxt / Parcel build logs,
# Bundler / RSpec / RuboCop / Rake tool output, SwiftPM / Xcode build and test logs,
# TypeScript / ESLint / Ruff / mypy
# diagnostics, grep/ripgrep results,
# diffs, JSON, Rust/Python/Go/JVM/Node.js/.NET stack traces, and generic logs.
cargo test 2>&1 | tokpress trim
pytest 2>&1 | tokpress trim --kind test
npm install 2>&1 | tokpress trim
pip install -r requirements.txt 2>&1 | tokpress trim --kind install
docker build . 2>&1 | tokpress trim --kind container
./gradlew build 2>&1 | tokpress trim
mvn test 2>&1 | tokpress trim
terraform plan 2>&1 | tokpress trim
tofu apply 2>&1 | tokpress trim --kind terraform
kubectl rollout status deployment/web 2>&1 | tokpress trim
kubectl describe pod web-7d9f8c6b4-x2kqp 2>&1 | tokpress trim --kind kubernetes
npm run build 2>&1 | tokpress trim --kind frontend
bundle install 2>&1 | tokpress trim --kind ruby
bundle exec rspec 2>&1 | tokpress trim --kind ruby
bundle exec rubocop 2>&1 | tokpress trim --kind ruby
swift build 2>&1 | tokpress trim --kind swift
swift test 2>&1 | tokpress trim --kind swift
xcodebuild -scheme App build 2>&1 | tokpress trim --kind swift
tsc --noEmit 2>&1 | tokpress trim
ruff check . 2>&1 | tokpress trim
npx eslint . 2>&1 | tokpress trim
rg -n "fetch_user" src | tokpress trim
git diff | tokpress trim --kind diff
curl -s localhost:8080/api | tokpress trim --kind json

# Count estimated tokens.
cat prompt.txt | tokpress count
cat prompt.txt | tokpress count --json
cat prompt.txt | tokpress count --chars-per-token 3

# See what was saved (stderr only, stdout stays pipeable).
cargo test 2>&1 | tokpress trim --stats > test.txt

# Keep selected lossy categories instead of using their defaults.
cargo test 2>&1 | tokpress trim --no-drop-passing-tests
git diff | tokpress trim --no-elide-diff-context
tokpress trim --kind stacktrace --no-drop-std-frames < backtrace.txt
tokpress trim --kind diagnostics --no-drop-diagnostic-context < tsc.txt
tokpress trim --kind native --no-drop-native-progress < build.log
tokpress trim --kind terraform --no-drop-terraform-progress < plan.txt
tokpress trim --kind kubernetes --no-drop-kubernetes-progress < describe.txt
tokpress trim --kind frontend --no-drop-frontend-progress < build.log
tokpress trim --kind ruby --no-drop-ruby-progress < rspec.log
tokpress trim --kind swift --no-drop-swift-progress < build.log
tokpress trim --kind log --no-collapse-repeats < repeated.log
```

By default, `trim` strips ANSI escapes, drops passing test lines (cargo, pytest, `go test`,
Jest/Vitest, Maven surefire test-class starts and sbt ScalaTest rows), elides long unchanged diff
context, drops library stack frames from Rust, Python,
Go, JVM, Node.js and .NET traces (only when an application frame remains), removes source
excerpts from TypeScript/ESLint/Ruff/mypy diagnostics, drops Terraform/OpenTofu provider discovery,
refresh and wait progress, drops kubectl rollout waits, unchanged apply results and normal
describe/port-forward events, drops frontend bundler banners and phase progress, drops Bundler gem
rows, RSpec/RuboCop dot runs and Rake task progress, drops SwiftPM compile-step/package-fetch
and xcodebuild step progress plus XCTest started/passed rows, and collapses consecutive repeated lines. Each lossy category has an independent opt-out flag shown
above; error and diagnostic retention checks remain active in every configuration. Stack traces
always keep the panic/exception header, every `Caused by:`/inner-exception message, every
application frame with its `file:line` location, and a counted marker for removed library frames;
a trace made only of library frames is left unchanged. Test reports
keep every `FAILED`/`FAIL`/`✕` line, exception or error message, `file:line` location, application
stack frame and result summary, and replace the removed passes with a counted marker; library
frames inside an embedded trace follow the same rules. Grep/ripgrep result
lists are regrouped under one `path:` header per run of matches from the same file: every line
number and every byte of matched content is kept, and any line that looks like a diagnostic
(`error`, `warning`, panic, assertion, `file:line`, stack frame) stays completely verbatim with
its full path. Package-manager install logs keep every `WARN`/`ERR!`/`ERROR`/`WARNING` line,
deprecation and peer-dependency notice, collected package, existing installation, dependency
summary and final result; only transient progress (registry fetches, cache hits, download
meters, step banners, spinner frames, release notices) is replaced by a counted marker, and a
failed registry fetch with an HTTP 4xx/5xx status is retained as diagnostic context. Container
build/pull logs keep every Dockerfile step, BuildKit command output, warning or compiler
diagnostic, failing instruction and final image tag/digest; only layer meters, cache banners,
internal loading, export-layer progress and intermediate IDs are counted and removed.
JVM build logs (Gradle, Maven, sbt) keep every Kotlin `e:`/`w:` line, Java compiler error with
its source excerpt and caret, `[ERROR]`/`[WARNING]` row, stack trace and `file:line` location,
failing task/test line, `* What went wrong:`/`* Try:` hint, `BUILD FAILURE`/`BUILD FAILED`,
`[INFO] BUILD FAILURE`, `[error] Failed: Total ...` summary and the final `Total time` line;
only wrapper/daemon startup, dependency downloads, artifact transforms, configuration-cache
bookkeeping, per-task execution, compiler/resource-copy progress and passing test rows are
counted and removed. A failed Gradle/Maven build can still contain a Java/Scala traceback, which
follows the stack-frame rules above.
Native CMake/Ninja/Meson/MSVC build logs keep every compiler diagnostic (`error:`/`warning:`/
`note:`, MSVC `error Cxxxx`), source excerpt and caret, `file:line:column` or
`file(line,column)` location, linker error (`undefined reference to ...`, `collect2: error:`),
failing `make`/`ninja` row, CMake `-- Configuring done` / `-- Generating done` / `-- Found ...`
result, the final `[100%] Built target ...` row, and every MSVC `Build FAILED.` /
`Build succeeded.` / `========== Build: ... ==========` / `Time Elapsed` summary. Only CMake
configure probes, per-object build rows, Meson's configure preamble, Ninja step rows and MSVC
source-name/compile progress are counted and removed; detection needs a real tool marker plus two
progress rows, so an application log that merely mentions CMake or prints a `[ 10%]` row stays
generic.
Terraform/OpenTofu logs keep the whole plan (every `# resource will ...` comment and attribute
change, including `# forces replacement`), every `Error:`/`Warning:` block with its
`on file.tf line N:` location and source excerpt, and the `Plan:`, `Apply complete!`,
`Destroy complete!`, `No changes.` and `Outputs:` summaries; only provider discovery/download,
`Reading...` / `Refreshing state...` rows and per-resource wait timers are counted and removed.
A provider panic inside an apply follows the stack-frame rules above.
kubectl output keeps every `created` / `configured` / `deleted` result and rollout success
summary, every `Warning` event (`BackOff`, `Unhealthy`, `FailedMount`, ...), probe failure,
`file:line` log location, container state/reason, exit code and `Conditions:` row, and every
`Error from server (...)` block with its detail lines; only rollout wait timers, `unchanged`
apply results, normal container lifecycle events and per-connection port-forward rows are
counted and removed. A controller crash inside kubectl output follows the stack-frame rules
above. Detection needs a real kubectl marker plus two progress lines, so an application log
that merely mentions Kubernetes stays generic.
Frontend bundler logs (Vite, webpack, Next.js, Rollup, Astro, Nuxt and Parcel) keep every bundler
error/warning (`ERROR in ...`, `[vite:...]`, `[!]`, `@parcel/...`, `Failed to compile.`), source
file and `file:line:column` location, code frame and caret, emitted asset table, Next.js route
table and final build summary; only banners, phase lines, module inventories and timing progress
are counted and removed. A Node.js/plugin traceback inside a build follows the stack-frame rules
above. Detection needs a real bundler marker plus two progress lines, so an application log that
merely mentions Vite or webpack stays generic.
Ruby toolchain logs keep Bundler resolution errors and `Bundle complete!`, RSpec's `Failures:` /
`Failed examples:` blocks with every `Failure/Error:`, failing example, backtrace `file:line` frame
and `N examples, M failures` summary, RuboCop's `path.rb:line:column: C/W/E: ...` offense headers
with message, source excerpt, caret and `files inspected` summary, and Rake's `rake aborted!`,
exception, task frames and `Tasks: TOP =>` summary. Only gem fetch/install/use rows, resolution and
`Inspecting N files` banners, dot progress runs, RSpec timing and Rake invoke/execute rows are
counted and removed. Detection needs a real Ruby tool marker plus two progress lines, so an
application log that merely mentions RSpec or Bundler stays generic.
SwiftPM/Xcode logs keep Swift compiler errors, warnings, notes, `file.swift:line:column` locations and
source/caret excerpts, `** BUILD FAILED **` and `=== BUILD TARGET ... ===`, the
`The following build commands failed:` block, every XCTest failing case with its assertion and
`Executed N tests, with M failures` summary, and `Build complete!`. Only compile-step counters,
package fetch/version chatter, xcodebuild step banners and XCTest started/passed rows are counted
and removed. Detection needs a real Swift/Xcode marker plus two progress lines, so an application
log that merely mentions Swift stays generic.
TypeScript/ESLint/Ruff/mypy diagnostics keep every header, error/warning message, note, help
line, `file:line:column` location and summary; only the repeated source excerpt (the numbered
code line and its caret underline, or Ruff's gutter) is replaced by one counted marker.
Detection requires a real tool header plus excerpt lines or a tool summary, so a generic
application log that merely contains the word `error` is not reclassified.

`trim` never makes output larger in estimated tokens or bytes: if compression cannot help (or
the input is malformed, unknown, or not UTF-8), the original text is passed through unchanged.
Errors, failing test names, panic messages, exception types and `file:line` locations are
preserved by design; removed runs are replaced with `[tokpress: N ... omitted]` markers.
`trim` and `count` reject stdin larger than 16 MiB (16,777,216 bytes) to bound memory use.
