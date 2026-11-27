'use strict';

// Exported for the thin `tokpress` launcher: absolute path to the bundled
// native binary. The binary is added from the matching release archive when
// the npm packages are prepared; it is never committed to git.
const path = require('node:path');

module.exports = path.join(__dirname, 'bin', process.platform === 'win32' ? 'tokpress.exe' : 'tokpress');
