// Catches the mistakes that break a release or its download links.
//   node tools/check_release.cjs                 versions, document links, extension code
//   node tools/check_release.cjs --tag v1.2.3    also: the tag matches the version
//   node tools/check_release.cjs --online        also: every public link in the documents opens
//   node tools/check_release.cjs --set 1.2.3     writes a new version everywhere
const { existsSync, readFileSync, readdirSync, writeFileSync } = require('node:fs');
const { spawnSync } = require('node:child_process');
const path = require('node:path');

const root = path.join(__dirname, '..');
const read = (file) => readFileSync(path.join(root, file), 'utf8');
const option = (name) => { const at = process.argv.indexOf(name); return at < 0 ? null : process.argv[at + 1] || ''; };
const problems = [];

// Every place that repeats the version. The first one is the source of truth.
const VERSIONS = [
  ['native/Cargo.toml', /^(version = ")([^"]+)/m],
  ['native/Cargo.lock', /(name = "parcel-downloads"\r?\nversion = ")([^"]+)/],
  ['extension/manifest.json', /("version": ")([^"]+)/],
  ['installer/ByteBoost.iss', /(#define AppVersion ")([^"]+)/],
  ['native/assets/byteboost.manifest', /(name="ByteBoost\.ByteBoost" version=")(\d+\.\d+\.\d+)/],
  ['PROJECT_CONTEXT.md', /(\| Version \| )(\d+\.\d+\.\d+)/],
];
const wanted = option('--set');
if (wanted !== null) {
  if (!/^\d+\.\d+\.\d+$/.test(wanted)) { console.error('Give a version like 1.2.3.'); process.exit(1); }
  for (const [file, pattern] of VERSIONS) writeFileSync(path.join(root, file), read(file).replace(pattern, `$1${wanted}`));
}
const version = VERSIONS[0][1].exec(read(VERSIONS[0][0]))?.[2];
for (const [file, pattern] of VERSIONS) {
  const found = pattern.exec(read(file))?.[2];
  if (found !== version) problems.push(`${file} says version ${found}, but native/Cargo.toml says ${version}.`);
}
const tag = option('--tag');
if (tag !== null && tag !== `v${version}`) problems.push(`The tag is ${tag}, but the app is version ${version}.`);

// The project's address. After a rename GitHub forwards old links, but only until the old name is reused.
const repository = /OFFICIAL_REPOSITORY: &str = "([^"]+)"/.exec(read('native/src/update.rs'))?.[1];
const home = `https://github.com/${repository}`;
const owner = `github.com/${repository?.split('/')[0]}/`;

// Documents: files they point to exist, and downloads never depend on one version being published.
const DOCS = ['README.md', 'CHANGELOG.md', '.github/CODE_OF_CONDUCT.md', 'llms.txt', 'PROJECT_CONTEXT.md', 'MECHANICS.md', '.github/CONTRIBUTING.md', '.github/SECURITY.md', '.github/ISSUE_TEMPLATE/config.yml',
  'release/README.txt', 'linux/README.txt', 'macos/README.txt', 'extension/INSTALL.txt', 'installer/ByteBoost.iss'];
for (const file of [...DOCS, 'package.json', 'native/Cargo.toml']) {
  for (const [, name] of read(file).matchAll(new RegExp(`${owner.replaceAll('.', '\\.')}([\\w-]+)`, 'g'))) {
    if (`${owner}${name}` !== `github.com/${repository}`) problems.push(`${file} uses the project name "${name}", but native/src/update.rs says ${repository}.`);
  }
}
if (!read('CHANGELOG.md').includes(`\n## ${version}`)) problems.push(`CHANGELOG.md has no entry for version ${version}.`);
const workflow = read('.github/workflows/release.yml');
const links = new Set();
for (const file of DOCS) {
  const text = read(file);
  const pointed = [...text.matchAll(/\]\((?!https?:|#|mailto:)([^)#]+)/g), ...text.matchAll(/(?:src|href)="(?!https?:|#)([^"#]+)"/g)];
  for (const [, target] of pointed) {
    if (!existsSync(path.join(root, path.dirname(file), target))) problems.push(`${file} links to ${target}, which does not exist.`);
  }
  for (const [found] of text.matchAll(/https?:\/\/[^\s)<>"'`|]+/g)) {
    const link = found.replace(/[.,;]+$/, '');
    links.add(link);
    if (link.includes('/releases/download/')) problems.push(`${file} links to one fixed release. Use /releases/latest/download/ so it always works: ${link}`);
    const name = /\/releases\/latest\/download\/(.+)$/.exec(link)?.[1];
    if (name && !workflow.includes(`files/${name}`)) problems.push(`${file} links to ${name}, which the release workflow does not publish.`);
  }
}

for (const file of readdirSync(path.join(root, 'extension')).filter((name) => name.endsWith('.js'))) {
  const source = read(`extension/${file}`);
  const type = /^(import|export) /m.test(source) ? 'module' : 'commonjs';
  const check = spawnSync(process.execPath, [`--input-type=${type}`, '--check', '-'], { input: source, encoding: 'utf8' });
  if (check.status !== 0) problems.push(`extension/${file} has a syntax error:\n${check.stderr}`);
}

async function opens(link) {
  let last = '';
  for (let attempt = 0; attempt < 3; attempt += 1) {
    try {
      const reply = await fetch(link, { method: 'HEAD', signal: AbortSignal.timeout(20000) });
      if (reply.ok) {
        const moved = link.startsWith(home) && /^https:\/\/github\.com\/(?!login)/.test(reply.url) && !reply.url.startsWith(home);
        if (moved) problems.push(`The project moved to ${reply.url}. Update this link: ${link}`);
        return;
      }
      last = `status ${reply.status}`;
      // Some sites refuse automated visits; that does not mean the page is gone.
      if ([401, 403, 405, 429].includes(reply.status)) return;
    } catch (error) { last = error.message; }
    await new Promise((done) => setTimeout(done, 2000));
  }
  problems.push(`Broken link (${last}): ${link}`);
}

(async () => {
  if (process.argv.includes('--online')) await Promise.all([...links].map(opens));
  if (problems.length) { console.error(problems.map((problem) => `- ${problem}`).join('\n')); process.exitCode = 1; } else console.log(`All good: version ${version}, ${links.size} links.`);
})();
