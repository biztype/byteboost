// Prints the text of a GitHub release: what is new in this version, from CHANGELOG.md.
//   node tools/release_notes.cjs            the version in native/Cargo.toml
//   node tools/release_notes.cjs v1.2.3     another version
const { readFileSync } = require('node:fs');
const path = require('node:path');

const read = (file) => readFileSync(path.join(__dirname, '..', file), 'utf8').replaceAll('\r\n', '\n');
const version = (process.argv[2] || /^version = "([^"]+)"/m.exec(read('native/Cargo.toml'))[1]).replace(/^v/, '');

// From this version's heading to the next one.
const entry = read('CHANGELOG.md').split(/^## /m).find((part) => part.split('\n')[0].trim() === version);
const changes = entry?.slice(entry.indexOf('\n')).trim();
if (!changes) { console.error(`CHANGELOG.md says nothing about version ${version}.`); process.exit(1); }

// The changelog wraps its lines, but a release page would show every line break.
const text = changes.replace(/\n +(?=\S)/g, ' ').replace(/([^\n])\n(?=[^\n#-])/g, '$1 ');
console.log(`## What's new

${text}

### Mac

The new version is added here as \`ByteBoost-${version}-macos.dmg\` when its build finishes.
Until then, \`ByteBoost-macos.dmg\` is the previous version.

[Changes in every version](https://github.com/biztype/byteboost/blob/main/CHANGELOG.md)`);
