'use strict';

const assert = require('node:assert/strict');
const test = require('node:test');
const {
  PLATFORM_PACKAGES,
  packageNameFor,
  supportedPlatforms,
  githubPackagesName,
} = require('../lib/platform');

test('maps every supported platform/arch pair to a platform package', () => {
  assert.deepEqual(PLATFORM_PACKAGES, {
    'linux-x64': 'tokpress-linux-x64',
    'linux-arm64': 'tokpress-linux-arm64',
    'darwin-x64': 'tokpress-darwin-x64',
    'darwin-arm64': 'tokpress-darwin-arm64',
    'win32-x64': '@tokpress/win32-x64',
    'win32-arm64': '@tokpress/win32-arm64',
  });
});

test('packageNameFor covers all six release targets', () => {
  assert.equal(packageNameFor('linux', 'x64'), 'tokpress-linux-x64');
  assert.equal(packageNameFor('linux', 'arm64'), 'tokpress-linux-arm64');
  assert.equal(packageNameFor('darwin', 'x64'), 'tokpress-darwin-x64');
  assert.equal(packageNameFor('darwin', 'arm64'), 'tokpress-darwin-arm64');
  assert.equal(packageNameFor('win32', 'x64'), '@tokpress/win32-x64');
  assert.equal(packageNameFor('win32', 'arm64'), '@tokpress/win32-arm64');
  assert.equal(supportedPlatforms().length, 6);
});

test('unknown platforms return null instead of guessing', () => {
  assert.equal(packageNameFor('freebsd', 'x64'), null);
  assert.equal(packageNameFor('linux', 'ia32'), null);
  assert.equal(packageNameFor('darwin', 'ppc64'), null);
});

test('githubPackagesName prefixes unscoped names and flattens scoped ones', () => {
  assert.equal(githubPackagesName('tokpress-linux-x64'), '@foisalislambd/tokpress-linux-x64');
  assert.equal(githubPackagesName('tokpress-darwin-arm64'), '@foisalislambd/tokpress-darwin-arm64');
  assert.equal(githubPackagesName('@tokpress/win32-x64'), '@foisalislambd/tokpress-win32-x64');
  assert.equal(githubPackagesName('@tokpress/win32-arm64'), '@foisalislambd/tokpress-win32-arm64');
});
