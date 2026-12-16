import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import test from 'node:test';

import { combinedReleaseNotes, verifyDesktopReleaseTargets } from './assemble-release.mjs';
import { ELECTRON_PACKAGE_TARGETS } from './select-electron-package-matrix.mjs';
import { electronArtifactNames } from './package-electron.mjs';

test('full desktop releases require all architectures, installers, portable packages and updater feeds', () => {
  const source = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-release-matrix-'));
  const commit = 'a'.repeat(40);
  for (const target of ELECTRON_PACKAGE_TARGETS) {
    const directory = path.join(source, `YAQMC-electron-${target.os}-${target.arch}-${commit}`);
    mkdirSync(directory);
    for (const name of electronArtifactNames(target)) {
      assert.throws(() => verifyDesktopReleaseTargets(source, commit), /Missing/u);
      writeFileSync(path.join(directory, name), 'fixture');
    }
    // macOS has no in-place updater, so it is the one desktop target without a feed.
    if (target.arch === 'x64' && target.os !== 'macos') {
      assert.throws(() => verifyDesktopReleaseTargets(source, commit), /Missing/u);
      writeFileSync(
        path.join(directory, target.os === 'windows' ? 'latest.yml' : 'latest-linux.yml'),
        'fixture',
      );
    }
    if (target.os === 'windows') {
      writeFileSync(path.join(directory, `updater-windows-${target.arch}.yml`), 'fixture');
    }
  }
  assert.doesNotThrow(() => verifyDesktopReleaseTargets(source, commit));
  assert.throws(() => verifyDesktopReleaseTargets(source, 'b'.repeat(40)), /Missing/u);
  assert.throws(() => verifyDesktopReleaseTargets(source, commit, 'unknown'), /Invalid/u);
  assert.doesNotThrow(() => verifyDesktopReleaseTargets(source, commit, 'macos'));
});

test('desktop release notes only claim notarization for signed builds', () => {
  const unsigned = combinedReleaseNotes();
  assert.match(unsigned, /^# YAQMC 发布说明 \/ Release notes/mu);
  assert.match(unsigned, /^## YAQMC 桌面版 \/ Desktop release/mu);
  assert.match(unsigned, /ad-hoc signed and are not notarized/u);
  assert.match(unsigned, /未经公证/u);
  assert.doesNotMatch(unsigned, /signed with a Developer ID and notarized/u);
  const signed = combinedReleaseNotes({ macosNotarized: true });
  assert.match(signed, /signed with a Developer ID and notarized/u);
  assert.doesNotMatch(signed, /not notarized/u);
});
