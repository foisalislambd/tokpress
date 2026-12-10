#!/usr/bin/env node
'use strict';

// Thin launcher for the tokpress binary. All real work happens in the Rust
// program; this file only finds the prebuilt binary installed by the matching
// optional dependency and forwards arguments, stdin/stdout/stderr and the exit
// code. It never reads or logs credentials.

const { spawn } = require('node:child_process');
const { existsSync } = require('node:fs');
const path = require('node:path');
const { packageNameFor, supportedPlatforms, githubPackagesName } = require('../lib/platform');

function fail(message) {
  process.stderr.write(`tokpress: ${message}\n`);
  process.exit(1);
}

const packageName = packageNameFor(process.platform, process.arch);
if (!packageName) {
  fail(
    `no prebuilt binary for ${process.platform}-${process.arch}.\n` +
      `Supported: ${supportedPlatforms().join(', ')}.\n` +
      `Install with \`cargo install tokpress\` on this platform, or use \`tokpress trim\` from a release binary.`,
  );
}

// Public npm may use an unscoped name or a scoped one such as
// @tokpress/win32-x64. GitHub Packages always uses @foisalislambd/<flattened
// name>. Try the GitHub Packages name first, then the public name, so the
// same launcher works from either registry.
const packageCandidates = [githubPackagesName(packageName), packageName];

let binary;
let resolved = false;
for (const name of packageCandidates) {
  try {
    binary = require(name);
    resolved = true;
    break;
  } catch (error) {
    if (error && error.code === 'MODULE_NOT_FOUND') {
      continue;
    }
    throw error;
  }
}

if (!resolved) {
  // Convenience for contributors running `node npm/tokpress/bin/tokpress.js`
  // before the optional packages are published or installed.
  const devBinary = path.resolve(
    __dirname,
    '..',
    '..',
    '..',
    'target',
    'release',
    process.platform === 'win32' ? 'tokpress.exe' : 'tokpress',
  );
  if (existsSync(devBinary)) {
    binary = devBinary;
  } else {
    fail(
      `the optional dependency ${packageName} is not installed.\n` +
        `Reinstall with \`npm install -g tokpress\`, or build from source with \`cargo build --release\`.`,
    );
  }
}

if (typeof binary !== 'string' || !existsSync(binary)) {
  fail(`the prebuilt binary for ${process.platform}-${process.arch} is missing (expected ${binary}).`);
}

const child = spawn(binary, process.argv.slice(2), {
  stdio: 'inherit',
  windowsHide: false,
});

for (const signal of ['SIGINT', 'SIGTERM']) {
  process.on(signal, () => {
    try {
      child.kill(signal);
    } catch {
      // The child may have exited between the signal and this handler.
    }
  });
}

child.on('error', (error) => {
  fail(`could not start ${binary}: ${error.message}`);
});

child.on('exit', (code, signal) => {
  if (signal) {
    process.removeAllListeners(signal);
    try {
      process.kill(process.pid, signal);
    } catch {
      process.exit(1);
    }
    return;
  }
  process.exit(code === null ? 1 : code);
});
