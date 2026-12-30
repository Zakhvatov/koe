import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, copyFileSync, readFileSync, writeFileSync, rmSync } from 'node:fs';
import { dirname, join } from 'node:path';
import config from '../release.config.mjs';
import { currentVersion, setVersion, versionFiles } from './version.mjs';
import { generateNotes, verifyRelease, prepare } from './release-plugin.mjs';

test('release plan, metadata, assets and checksums in an isolated copy', async t => {
  const cwd = process.cwd();
  mkdirSync('.tmp', { recursive: true });
  const dir = mkdtempSync(join(cwd, '.tmp/release-'));
  t.after(() => {
    process.chdir(cwd);
    rmSync(dir, { recursive: true, force: true });
  });
  for (const file of versionFiles) {
    mkdirSync(dirname(join(dir, file)), { recursive: true });
    copyFileSync(file, join(dir, file));
  }
  process.chdir(dir);
  const version = '9.8.7';
  const context = { nextRelease: { version } };
  const names = ['windows-x64.zip', 'windows-x64-setup.exe', 'macos-arm64.dmg', 'macos-x64.dmg',
    'linux-x64.deb', 'linux-x64.tar.gz', 'linux-arm64.tar.gz'].map(s => 'Koe-' + version + '-' + s).sort();
  const notes = generateNotes({}, context);
  assert.ok(notes.includes('sudo xattr -dr com.apple.quarantine /Applications/Koe.app'));
  assert.equal(config.plugins.at(-1)[1].assets.length, 8);
  assert.throws(() => setVersion('v9'));
  setVersion('9.8.6');
  assert.equal(currentVersion(), '9.8.6');
  mkdirSync('release');
  process.env.RELEASE_VERSION = '9.8.6';
  await assert.rejects(verifyRelease({}, context), /version changed/);
  process.env.RELEASE_VERSION = version;
  await assert.rejects(verifyRelease({}, context), /Incomplete/);
  for (const file of names) {
    assert.ok(notes.includes('/download/v9.8.7/' + file));
    writeFileSync('release/' + file, Buffer.alloc(1048577, file));
  }
  await verifyRelease({}, context);
  await prepare({}, context);
  for (const path of versionFiles) assert.ok(readFileSync(path, 'utf8').includes('"9.8.7"'), path);
  assert.equal((readFileSync('Cargo.lock','utf8').match(/version = "9\.8\.7"/g) || []).length, 3);
  const sums = names.map(file => createHash('sha256').update(readFileSync('release/' + file)).digest('hex') + '  ' + file);
  assert.equal(readFileSync('release/SHA256SUMS.txt', 'utf8'), sums.join('\n') + '\n');
  rmSync('release/SHA256SUMS.txt');
  writeFileSync('release/' + names[0], '');
  await assert.rejects(verifyRelease({}, context), /Invalid asset/);
});
