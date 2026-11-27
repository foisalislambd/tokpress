# Homebrew formula for tokpress.
#
# This builds from the tagged source release, so it works on both Intel and
# Apple Silicon macOS as well as Linuxbrew without maintaining separate binary
# checksums. For prebuilt release binaries use npm or the install scripts.
#
# Release checklist (M9): update `version` and the `tag:` below to the new
# release tag. `scripts/update-homebrew.sh --version X.Y.Z` does both.
class Tokpress < Formula
  desc "Token-compression proxy and CLI for OpenAI- and Anthropic-compatible APIs"
  homepage "https://github.com/foisalislambd/tokpress"
  url "https://github.com/foisalislambd/tokpress.git",
      tag: "v0.0.1"
  version "0.0.1"
  license "Apache-2.0"
  head "https://github.com/foisalislambd/tokpress.git", branch: "main"

  depends_on "rust" => :build

  def install
    system "cargo", "install", *std_cargo_args(path: "crates/tokpress")
  end

  test do
    assert_match "tokpress", shell_output("#{bin}/tokpress --version")
    assert_match "1", pipe_output("#{bin}/tokpress count", "abcd")
  end
end
