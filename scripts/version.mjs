import { readFileSync, writeFileSync, readdirSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

const crates = readdirSync('crates', { withFileTypes: true })
  .filter(entry => entry.isDirectory()).map(entry => entry.name).sort();
const manifests = ['Cargo.toml', ...crates.map(name => 'crates/' + name + '/Cargo.toml')];
export const versionFiles = [...manifests, 'Cargo.lock', 'package.json', 'package-lock.json'];
const read = file => readFileSync(file, 'utf8');
const field = /^(version\s*=\s*)"[^"]+"/m;

export function currentVersion() {
  return read('Cargo.toml').split('[workspace.package]')[1].split('\n[')[0].match(field)[0].split('"')[1];
}

export function setVersion(version) {
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version)) throw Error('Expected X.Y.Z');
  const changes = new Map();
  for (const file of manifests) {
    const source = read(file);
    const section = file === 'Cargo.toml' ? '[workspace.package]' : '[package]';
    const start = source.indexOf(section);
    const block = source.slice(start).split('\n[')[0];
    if (start < 0 || !field.test(block)) throw Error('Missing version in ' + file);
    changes.set(file, source.replace(block, block.replace(field, '$1"' + version + '"')));
  }
  let lock = read('Cargo.lock');
  for (const name of crates) {
    const header = 'name = "' + name + '"';
    const block = lock.split('[[package]]').find(s => s.trimStart().startsWith(header));
    if (!block || !field.test(block) || block.includes('source =')) throw Error('Missing local crate ' + name);
    lock = lock.replace(block, block.replace(field, '$1"' + version + '"'));
  }
  changes.set('Cargo.lock', lock);
  for (const file of ['package.json', 'package-lock.json']) {
    const pkg = JSON.parse(read(file));
    pkg.version = version;
    if (pkg.packages) pkg.packages[''].version = version;
    changes.set(file, JSON.stringify(pkg, null, 2) + '\n');
  }
  for (const [file, text] of changes) writeFileSync(file, text);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const version = process.argv[2] || currentVersion();
  if (process.argv[2]) setVersion(version);
  console.log(version);
}
