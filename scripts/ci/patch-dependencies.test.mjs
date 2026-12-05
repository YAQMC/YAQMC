import assert from 'node:assert/strict';
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { createHash } from 'node:crypto';
import { createRequire } from 'node:module';
import { Readable, Transform } from 'node:stream';
import { pipeline } from 'node:stream/promises';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';
import vm from 'node:vm';
import * as tar from 'tar';
import * as asar from '@electron/asar';
import {
  patchAmll,
  patchNodeGyp,
  patchNodeGypSource,
  patchSource,
  patchTemp,
  patchTempSource,
} from '../patch-dependencies.mjs';

const repositoryRoot = path.resolve(import.meta.dirname, '..', '..');
const installed = path.join(repositoryRoot, 'node_modules', '@applemusic-like-lyrics', 'core');

test('patches original anchors and does not apply the modification twice', () => {
  const original = [
    '\tgenerateWebAnimationBasedMaskImage() {\n\t}\n',
    '\tasync enable(maskAnimationTime = this.lyricPlayer.getCurrentTime(), shouldPlay = this.lyricPlayer.getIsPlaying()) {\n\t\tthis.isEnabled = true;\n\t}\n',
    '\tdisposeElements() {\n\t}\n',
  ].join('');
  const patched = patchSource(original);
  assert.notEqual(patched, original);
  assert.match(patched, /mainElement\.style\.opacity = "var\(--dark-mask-alpha, 1\)"/);
  assert.match(patched, /this\.maskAnimated = true/);
  assert.match(patched, /this\.maskAnimated = false/);
  assert.equal(patchSource(patched), patched);
});

function copyInstalled(version) {
  const root = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-amll-'));
  const target = path.join(root, 'node_modules', '@applemusic-like-lyrics', 'core');
  mkdirSync(path.join(target, 'dist'), { recursive: true });
  for (const file of ['amll-core.mjs', 'amll-core.cjs']) {
    cpSync(path.join(installed, 'dist', file), path.join(target, 'dist', file));
  }
  writeFileSync(path.join(target, 'package.json'), JSON.stringify({ version }));
  return { root, target };
}

test('patches both AMLL builds once and keeps them parseable', () => {
  const { root, target } = copyInstalled('0.5.2');
  const pristine = readFileSync(path.join(installed, 'dist', 'amll-core.cjs'), 'utf8');
  // The installed copy may already be patched by postinstall; compare against a re-patch.
  assert.equal(patchAmll(root), 'patched');
  const once = readFileSync(path.join(target, 'dist', 'amll-core.cjs'), 'utf8');
  assert.equal(patchAmll(root), 'patched');
  assert.equal(readFileSync(path.join(target, 'dist', 'amll-core.cjs'), 'utf8'), once);
  assert.equal(once.split('yaqmc-patch: amll-inactive-line-opacity').length - 1, 1);
  assert.equal(patchSource(pristine), once);
  new vm.Script(`(function (exports, require, module) {${once}\n})`);
  assert.match(
    readFileSync(path.join(target, 'dist', 'amll-core.mjs'), 'utf8'),
    /maskAnimated = true/,
  );
});

test('leaves other AMLL versions alone and rejects unknown builds', () => {
  const { root, target } = copyInstalled('0.6.0');
  const before = readFileSync(path.join(target, 'dist', 'amll-core.mjs'), 'utf8');
  assert.equal(patchAmll(root), 'skipped');
  assert.equal(readFileSync(path.join(target, 'dist', 'amll-core.mjs'), 'utf8'), before);
  assert.throws(() => patchSource('class X {}'), /anchor matched 0 times/);
});

test('native header downloads retain streaming checksums and tar 8 extraction', async (context) => {
  const root = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-node-headers-'));
  context.after(() => rmSync(root, { recursive: true, force: true }));
  const sourceDir = path.join(root, 'source');
  const tarExtractDir = path.join(root, 'output');
  mkdirSync(path.join(sourceDir, 'node', 'include'), { recursive: true });
  mkdirSync(tarExtractDir);
  writeFileSync(path.join(sourceDir, 'node', 'include', 'node.h'), 'header contents');
  writeFileSync(path.join(sourceDir, 'node', 'skip.txt'), 'not a header');
  const archive = path.join(root, 'headers.tar.gz');
  await tar.create({ cwd: sourceDir, file: archive, gzip: true }, ['node']);
  assert.equal(patchNodeGyp(repositoryRoot), 'patched');
  const installedSource = readFileSync(
    path.join(repositoryRoot, 'node_modules', 'node-gyp', 'lib', 'install.js'),
    'utf8',
  );
  assert.equal(patchNodeGypSource(installedSource), installedSource);
  const callback = installedSource.match(
    /async function extractNodeHeaders \(source\) \{[\s\S]*?\n {14}\}/,
  )?.[0];
  assert.ok(callback);
  const warnings = [];
  const extract = vm.runInNewContext(`(${callback})`, {
    tar,
    tarExtractDir,
    isValid: (name) => name.endsWith('.h'),
    onwarn: (code) => warnings.push(code),
  });
  const bytes = readFileSync(archive);
  const checksum = createHash('sha256');
  await pipeline(
    Readable.from([bytes.subarray(0, 100), bytes.subarray(100)]),
    new Transform({
      transform(chunk, _encoding, done) {
        checksum.update(chunk);
        done(null, chunk);
      },
    }),
    extract,
  );
  assert.equal(checksum.digest('hex'), createHash('sha256').update(bytes).digest('hex'));
  assert.equal(
    readFileSync(path.join(tarExtractDir, 'include', 'node.h'), 'utf8'),
    'header contents',
  );
  assert.equal(existsSync(path.join(tarExtractDir, 'skip.txt')), false);
  assert.deepEqual(warnings, []);
  assert.throws(() => patchNodeGypSource('unknown build'), /anchor must match exactly once/);
});

test('updated packaging dependencies create readable ASARs and clean tracked temporary directories', async (context) => {
  const root = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-packaging-compat-'));
  context.after(() => rmSync(root, { recursive: true, force: true }));
  const source = path.join(root, 'app{test}');
  mkdirSync(source);
  writeFileSync(path.join(source, 'main.js'), 'console.log("ready");');
  const archive = path.join(root, 'app.asar');
  await asar.createPackage(source, archive);
  assert.equal(asar.extractFile(archive, 'main.js').toString(), 'console.log("ready");');
  assert.equal(patchTemp(repositoryRoot), 'patched');
  const tempSource = readFileSync(
    path.join(repositoryRoot, 'node_modules', 'temp', 'lib', 'temp.js'),
    'utf8',
  );
  assert.equal(patchTempSource(tempSource), tempSource);
  assert.throws(() => patchTempSource('unknown build'), /anchors must match exactly once/);
  const require = createRequire(import.meta.url);
  const temp = require('temp').track();
  const asynchronous = temp.mkdirSync({ dir: root, prefix: 'async-' });
  writeFileSync(path.join(asynchronous, 'file'), 'temporary');
  await new Promise((resolve, reject) =>
    temp.cleanup((error) => (error ? reject(error) : resolve())),
  );
  assert.equal(existsSync(asynchronous), false);
  const synchronous = temp.mkdirSync({ dir: root, prefix: 'sync-' });
  writeFileSync(path.join(synchronous, 'file'), 'temporary');
  temp.cleanupSync();
  assert.equal(existsSync(synchronous), false);
});
