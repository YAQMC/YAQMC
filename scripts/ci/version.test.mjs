import assert from 'node:assert/strict';
import test from 'node:test';

import { assertReleaseTag, releaseVersion } from './version.mjs';

test('accepts stable and prerelease release versions', () => {
  for (const version of [
    '0.1.0',
    '0.1.0-alpha.12',
    '0.1.0-beta.6',
    '0.1.0-nightly.1',
    '0.1.0-rc.1',
  ]) {
    assert.equal(releaseVersion(version).versionName, version);
  }
});

test('rejects formats that cannot be used as release versions', () => {
  for (const version of [
    'v1.2.3',
    '01.2.3',
    '1.02.3',
    '1.2.03',
    '1.2.3-beta.01',
    '1.2',
    '1.2.3-preview.1',
    '1.2.3-beta',
    '1.2.3+build',
  ]) {
    assert.throws(() => releaseVersion(version), /Release version/);
  }
});

test('requires the Git tag to exactly match the canonical version', () => {
  assert.equal(assertReleaseTag('0.1.0-beta.7', 'v0.1.0-beta.7'), 'v0.1.0-beta.7');
  assert.throws(
    () => assertReleaseTag('0.1.0-beta.7', 'v0.1.0'),
    /does not match canonical version/,
  );
});
