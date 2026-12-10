'use strict';

// Map Node's `process.platform` + `process.arch` pairs to the optional
// dependency that ships the matching prebuilt binary. Keep this table in sync
// with packaging/targets.json; tests assert that it matches.
const PLATFORM_PACKAGES = Object.freeze({
  'linux-x64': 'tokpress-linux-x64',
  'linux-arm64': 'tokpress-linux-arm64',
  'darwin-x64': 'tokpress-darwin-x64',
  'darwin-arm64': 'tokpress-darwin-arm64',
  'win32-x64': '@tokpress/win32-x64',
  'win32-arm64': '@tokpress/win32-arm64',
});

/**
 * Return the npm package that supplies the binary for a platform/arch pair,
 * or null when tokpress has no prebuilt binary for it.
 */
function packageNameFor(platform = process.platform, arch = process.arch) {
  return PLATFORM_PACKAGES[`${platform}-${arch}`] || null;
}

/** Human-readable list of supported platform/arch pairs. */
function supportedPlatforms() {
  return Object.keys(PLATFORM_PACKAGES);
}

/**
 * GitHub Packages name for a public npm package. Unscoped names are prefixed
 * with @foisalislambd/. Already-scoped public names such as @tokpress/win32-x64
 * flatten to @foisalislambd/tokpress-win32-x64 so the scope always matches the
 * GitHub owner.
 */
function githubPackagesName(name) {
  const bare = name.startsWith('@') ? name.slice(1).replace(/\//g, '-') : name;
  return `@foisalislambd/${bare}`;
}

module.exports = {
  PLATFORM_PACKAGES,
  packageNameFor,
  supportedPlatforms,
  githubPackagesName,
};
