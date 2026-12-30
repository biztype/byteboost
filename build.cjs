const { spawnSync } = require('node:child_process');
const { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, renameSync, rmdirSync, rmSync } = require('node:fs');
const path = require('node:path');
const { createHash } = require('node:crypto');
const { readFileSync, writeFileSync } = require('node:fs');

/** Zips a folder with forward-slash entry names, as the add-on stores require
 *  (Windows PowerShell's own zip tools write backslashes). */
function zipFolder(folder, zip) {
  rmSync(zip, { force: true });
  const packed = spawnSync('powershell', ['-NoProfile', '-Command',
    `Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem;
     $root = '${folder}';
     $zip = [IO.Compression.ZipFile]::Open('${zip}', 'Create');
     try { Get-ChildItem $root -Recurse -File | ForEach-Object {
       $name = $_.FullName.Substring($root.Length + 1).Replace('\\', '/');
       [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($zip, $_.FullName, $name, 'Optimal') } }
     finally { $zip.Dispose() }`], { stdio: 'inherit' });
  if (packed.status !== 0) console.warn(`Could not create ${path.basename(zip)}`);
}

/** The extension for Firefox, which starts background.js from "scripts". Chrome shows a warning
 *  about that key, so only this package has it. */
function zipForFirefox(extension, zip) {
  const folder = mkdtempSync(path.join(path.dirname(zip), '.firefox-'));
  try {
    cpSync(extension, folder, { recursive: true });
    const file = path.join(folder, 'manifest.json');
    const manifest = JSON.parse(readFileSync(file, 'utf8'));
    manifest.background = { scripts: [manifest.background.service_worker], type: manifest.background.type };
    writeFileSync(file, JSON.stringify(manifest, null, 2) + '\n');
    zipFolder(folder, zip);
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

/** Build/release: what to upload for a release (GitHub release assets for auto-update). */
function makeRelease(output) {
  const version = /^version = "([^"]+)"/m.exec(readFileSync(path.join(__dirname, 'native', 'Cargo.toml'), 'utf8'))[1];
  const release = path.join(output, 'release');
  rmSync(release, { recursive: true, force: true });
  const bundle = path.join(release, `ByteBoost-${version}`);
  mkdirSync(bundle, { recursive: true });
  copyFileSync(path.join(output, 'ByteBoost.exe'), path.join(bundle, 'ByteBoost.exe'));
  cpSync(path.join(output, 'extension'), path.join(bundle, 'extension'), { recursive: true });
  copyFileSync(path.join(__dirname, 'release', 'README.txt'), path.join(bundle, 'README.txt'));
  const files = [
    [`ByteBoost-${version}-windows-x64.zip`, () => zipFolder(bundle, path.join(release, `ByteBoost-${version}-windows-x64.zip`))],
    ['ByteBoost.exe', () => copyFileSync(path.join(output, 'ByteBoost.exe'), path.join(release, 'ByteBoost.exe'))],
    [`ByteBoost-extension-${version}.zip`, () => copyFileSync(path.join(output, 'ByteBoost-extension.zip'), path.join(release, `ByteBoost-extension-${version}.zip`))],
    [`ByteBoost-extension-firefox-${version}.zip`, () => zipForFirefox(path.join(output, 'extension'), path.join(release, `ByteBoost-extension-firefox-${version}.zip`))],
  ];
  const sums = [];
  for (const [name, make] of files) {
    make();
    const hash = createHash('sha256').update(readFileSync(path.join(release, name))).digest('hex');
    sums.push(`${hash}  ${name}`);
  }
  rmSync(bundle, { recursive: true, force: true });
  writeFileSync(path.join(release, 'SHA256SUMS.txt'), sums.join('\n') + '\n');
  console.log(`Release ${version} ready in Build/release`);
}

// `node build.cjs linux`: build the Linux release in a Rust container (needs Docker).
if (process.argv[2] === 'linux') {
  const run = spawnSync('docker', ['run', '--rm',
    '-v', `${__dirname}:/app`, '-v', 'byteboost-cargo:/usr/local/cargo/registry', '-w', '/app',
    'rust:1-bookworm', 'sh', '-c', 'apt-get update -qq && apt-get install -y -qq libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev >/dev/null && sh linux/build.sh'], { stdio: 'inherit' });
  process.exit(run.status ?? 1);
}

const args = [
  'build', '--manifest-path', 'native/Cargo.toml', '--target-dir', 'target',
  '--release', '--locked',
];
const localCargo = '.tooling\\cargo-local.cmd';
const useLocalCargo = process.platform === 'win32'
  && existsSync(path.join(__dirname, localCargo))
  && existsSync(path.join(__dirname, '.tooling', 'rust', 'bin', 'cargo.exe'));
const build = useLocalCargo
  ? spawnSync(process.env.ComSpec || 'cmd.exe', ['/d', '/c', localCargo, ...args, '--offline'], {
    cwd: __dirname, stdio: 'inherit',
  })
  : spawnSync('cargo', args, { cwd: __dirname, stdio: 'inherit' });

if (build.error) console.error(build.error.message);
process.exitCode = build.status ?? 1;

if (build.status === 0 && process.platform === 'win32') {
  const output = path.join(__dirname, 'Build');
  const executable = 'ByteBoost.exe';
  mkdirSync(output, { recursive: true });
  const staging = mkdtempSync(path.join(output, '.package-'));
  const stagedExecutable = path.join(staging, executable);
  try {
    copyFileSync(path.join(__dirname, 'target', 'release', 'parcel-downloads.exe'), stagedExecutable);
    renameSync(stagedExecutable, path.join(output, executable));
  } finally {
    rmSync(stagedExecutable, { force: true });
    rmdirSync(staging);
  }
  // The app had earlier names; remove those older builds if they aren't in use.
  for (const old of ['Parcel Downloads.exe', 'Grabbit IDM.exe']) {
    try {
      rmSync(path.join(output, old), { force: true });
    } catch {
      console.warn(`${old} is still open; close it and delete it by hand.`);
    }
  }
  // Ship the browser extension beside the app so Settings can point people to it.
  cpSync(path.join(__dirname, 'extension'), path.join(output, 'extension'), { recursive: true, force: true });
  // A zip of the same folder, for the Chrome Web Store or Edge Add-ons.
  zipFolder(path.join(output, 'extension'), path.join(output, 'ByteBoost-extension.zip'));
  makeRelease(output);
}
