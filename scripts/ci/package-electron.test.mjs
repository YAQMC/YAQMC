import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { spawnSync } from 'node:child_process';
import test from 'node:test';
import { repositoryRoot } from './repo.mjs';
import {
  cargoBuildArgs,
  electronArtifactNames,
  electronBuilderArgs,
  electronRuntimeDownload,
  downloadElectronRuntime,
  isElectronCoreCross,
  parseElectronPackageArgs,
  packagingBuildEnvironment,
  packagingEnvironment,
  planElectronPackage,
  stageElectronArtifacts,
} from './package-electron.mjs';

const SCRIPT = path.join(repositoryRoot, 'scripts', 'ci', 'package-electron.mjs');
const WORKFLOW = path.join(repositoryRoot, '.github', 'workflows', 'ci.yml');

test('runtime archives match each target architecture including cross builds', () => {
  for (const os of ['windows', 'linux', 'macos']) {
    for (const arch of ['x64', 'arm64']) {
      const request = electronRuntimeDownload({ os, arch });
      assert.equal(request.platform, { windows: 'win32', linux: 'linux', macos: 'darwin' }[os]);
      assert.equal(request.arch, arch);
      assert.equal(request.artifactName, 'electron');
      const upstream = os === 'linux' && arch === 'arm64';
      assert.equal(request.version, upstream ? '43.8.3' : '43.8.3+wvcus');
      assert.equal(
        request.mirrorOptions.mirror,
        `https://github.com/${upstream ? 'electron/electron' : 'castlabs/electron-releases'}/releases/download/`,
      );
      assert.notEqual(request.unsafelyDisableChecksums, true);
    }
  }
  assert.throws(() => electronRuntimeDownload({ os: 'linux', arch: 'ia32' }));
});

test('runtime download passes the target request and propagates failures', async () => {
  const archive = await downloadElectronRuntime({ os: 'macos', arch: 'arm64' }, async (request) => {
    assert.equal(request.platform, 'darwin');
    assert.equal(request.arch, 'arm64');
    return '/cache/electron-darwin-arm64.zip';
  });
  assert.equal(archive, '/cache/electron-darwin-arm64.zip');
  await assert.rejects(
    downloadElectronRuntime({ os: 'linux', arch: 'arm64' }, async () => {
      throw new Error('archive verification failed');
    }),
    /archive verification failed/,
  );
});

test('Node 26 approves only the reviewed pinned install scripts', () => {
  const rootPackage = JSON.parse(readFileSync(path.join(repositoryRoot, 'package.json'), 'utf8'));
  assert.deepEqual(rootPackage.allowScripts, {
    'esbuild@0.25.12': true,
    'electron-winstaller@5.4.0': true,
  });
});

test('package-electron dry-run prints cargo, stage-core, and --publish never', () => {
  const result = spawnSync(
    process.execPath,
    [SCRIPT, '--os', 'windows', '--arch', 'x64', '--target', 'x86_64-pc-windows-msvc', '--dry-run'],
    { encoding: 'utf8' },
  );
  assert.equal(result.status, 0, result.stderr);
  const plan = JSON.parse(result.stdout);
  assert.deepEqual(plan.cargo, [
    'cargo',
    'build',
    '-p',
    'yaqmc-core',
    '--release',
    '--locked',
    '--target',
    'x86_64-pc-windows-msvc',
  ]);
  assert.ok(plan.stageCore.includes('--rust-target'));
  assert.ok(plan.stageCore.includes('x86_64-pc-windows-msvc'));
  assert.deepEqual(plan.frontendBuild, ['npm', 'run', 'ci:frontend-build']);
  assert.equal(plan.publish, 'never');
  assert.ok(plan.electronBuilder.includes('--publish'));
  assert.ok(plan.electronBuilder.includes('never'));
  assert.equal(plan.cross, false);
});

test('production packaging strips QA launch state without dropping package configuration', () => {
  const env = packagingEnvironment({
    PATH: 'toolchain',
    YAQMC_PREBUILT_FRONTEND: '1',
    YAQMC_ELECTRON_E2E: '1',
    YAQMC_DESKTOP_SMOKE: '1',
    YAQMC_UI_PERF_DIAG: '1',
    YAQMC_QA_ROOT: 'D:\\tmp\\qa',
  });
  assert.equal(env.PATH, 'toolchain');
  assert.equal(env.YAQMC_PREBUILT_FRONTEND, '1');
  assert.equal(env.YAQMC_ELECTRON_E2E, undefined);
  assert.equal(env.YAQMC_DESKTOP_SMOKE, undefined);
  assert.equal(env.YAQMC_UI_PERF_DIAG, undefined);
  assert.equal(env.YAQMC_QA_ROOT, undefined);
});

test('compile steps cannot inherit Windows signing credentials', () => {
  const env = packagingBuildEnvironment({
    PATH: 'toolchain',
    WIN_CSC_LINK: 'certificate-material',
    WIN_CSC_KEY_PASSWORD: 'certificate-password',
  });
  assert.equal(env.PATH, 'toolchain');
  assert.equal(env.WIN_CSC_LINK, undefined);
  assert.equal(env.WIN_CSC_KEY_PASSWORD, undefined);
});

test('optional empty signing inputs do not become certificate paths during packaging', () => {
  const inputs = {
    PATH: 'toolchain',
    CSC_IDENTITY_AUTO_DISCOVERY: 'false',
    CSC_LINK: '',
    CSC_KEY_PASSWORD: ' ',
    APPLE_API_KEY: '',
    APPLE_API_KEY_ID: '',
    APPLE_API_ISSUER: '',
    WIN_CSC_LINK: '',
    WIN_CSC_KEY_PASSWORD: '',
  };
  assert.deepEqual(packagingEnvironment(inputs), {
    PATH: 'toolchain',
    CSC_IDENTITY_AUTO_DISCOVERY: 'false',
  });
  assert.equal(inputs.CSC_LINK, '');
  assert.equal(packagingEnvironment({ CSC_LINK: 'developer-id.p12' }).CSC_LINK, 'developer-id.p12');
});

test('Windows arm64 is treated as a core cross-compile', () => {
  assert.equal(isElectronCoreCross({ os: 'windows', arch: 'arm64' }), true);
  assert.equal(isElectronCoreCross({ os: 'windows', arch: 'x64' }), false);
  assert.equal(isElectronCoreCross({ os: 'linux', arch: 'arm64' }), false);
  const plan = planElectronPackage({
    os: 'windows',
    arch: 'arm64',
    target: 'aarch64-pc-windows-msvc',
  });
  assert.equal(plan.cross, true);
  assert.ok(plan.electronBuilder.includes('--arm64'));
  assert.ok(plan.electronBuilder.includes('--win'));
  assert.ok(!plan.electronBuilder.includes('--linux'));
});

test('Linux builder args request AppImage deb rpm tar.gz and never publish', () => {
  const args = electronBuilderArgs({ os: 'linux', arch: 'x64' });
  assert.ok(args.includes('--config.linux.artifactName=YAQMC-linux-x64.${ext}'));
  assert.ok(args.includes('--linux'));
  assert.ok(args.includes('AppImage'));
  assert.ok(args.includes('deb'));
  assert.ok(args.includes('rpm'));
  assert.ok(args.includes('tar.gz'));
  assert.ok(args.includes('--x64'));
  assert.deepEqual(args.slice(-2), ['--publish', 'never']);
  assert.deepEqual(cargoBuildArgs('aarch64-unknown-linux-gnu').slice(-2), [
    '--target',
    'aarch64-unknown-linux-gnu',
  ]);
});

test('release Windows packages layer the fail-closed signing config', () => {
  const args = electronBuilderArgs({ os: 'windows', arch: 'x64', requireSigning: true });
  assert.deepEqual(args.slice(0, 4), [
    '--projectDir',
    '.',
    '--config',
    'electron-builder.release.yml',
  ]);
  assert.equal(args.filter((arg) => arg === '--config').length, 1);
  assert.throws(
    () => electronBuilderArgs({ os: 'linux', arch: 'x64', requireSigning: true }),
    /only for Windows and macOS/,
  );
});

test('unsigned Windows packages explicitly disable publisher verification; signed builds preserve it', () => {
  const unsigned = electronBuilderArgs({ os: 'windows', arch: 'x64' });
  assert.ok(unsigned.includes('--config.forceCodeSigning=false'));
  assert.ok(unsigned.includes('--config.win.verifyUpdateCodeSignature=false'));
  const signed = electronBuilderArgs({ os: 'windows', arch: 'x64', requireSigning: true });
  assert.ok(!signed.includes('--config.win.verifyUpdateCodeSignature=false'));
});

test('parseElectronPackageArgs treats --dry-run as a boolean', () => {
  const parsed = parseElectronPackageArgs([
    '--os',
    'linux',
    '--arch',
    'arm64',
    '--target',
    'aarch64-unknown-linux-gnu',
    '--dry-run',
  ]);
  assert.equal(parsed.os, 'linux');
  assert.equal(parsed.arch, 'arm64');
  assert.equal(parsed.target, 'aarch64-unknown-linux-gnu');
  assert.equal(parsed.dryRun, true);
});

test('stages named Electron artifacts and checksums without unpacked trees', () => {
  const root = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-electron-stage-'));
  mkdirSync(path.join(root, 'apps/desktop'), { recursive: true });
  writeFileSync(path.join(root, 'apps/desktop/package.json'), '{"version":"0.1.1"}');
  for (const name of electronArtifactNames({ os: 'windows', arch: 'x64' })) {
    writeFileSync(path.join(root, name), name);
  }
  writeFileSync(path.join(root, 'latest.yml'), 'version: 0.1.0\n');
  mkdirSync(path.join(root, 'win-unpacked'), { recursive: true });
  writeFileSync(path.join(root, 'win-unpacked', 'YAQMC.exe'), 'unpacked');
  const dest = stageElectronArtifacts({
    repoRoot: root,
    os: 'windows',
    arch: 'x64',
    sourceDir: root,
    buildInfo: {
      target: 'x86_64-pc-windows-msvc',
      profile: 'ci-release',
      lto: 'thin',
      codegenUnits: 8,
      bundles: ['nsis', 'portable'],
    },
  });
  assert.equal(dest, path.join(root, 'YAQMC-electron-windows-x64'));
  assert.equal(
    readFileSync(path.join(dest, 'YAQMC-windows-x64-setup.exe'), 'utf8'),
    'YAQMC-windows-x64-setup.exe',
  );
  assert.equal(
    readFileSync(path.join(dest, 'YAQMC-windows-x64-portable.exe'), 'utf8'),
    'YAQMC-windows-x64-portable.exe',
  );
  assert.equal(readFileSync(path.join(dest, 'latest.yml'), 'utf8'), 'version: 0.1.0\n');
  const buildInfo = JSON.parse(
    readFileSync(path.join(dest, 'build-info-windows-x64.json'), 'utf8'),
  );
  assert.equal(buildInfo.target, 'x86_64-pc-windows-msvc');
  assert.equal(buildInfo.profile, 'ci-release');
  assert.equal(buildInfo.lto, 'thin');
  assert.deepEqual(
    buildInfo.files.map(({ name }) => name),
    [
      'YAQMC-windows-x64-setup.exe',
      'YAQMC-windows-x64-portable.exe',
      'latest.yml',
      'updater-windows-x64.yml',
    ],
  );
  assert.ok(buildInfo.files.every(({ sha256 }) => /^[0-9a-f]{64}$/u.test(sha256)));
  const sums = readFileSync(path.join(dest, 'SHA256SUMS-electron-windows-x64.txt'), 'utf8');
  assert.match(sums, /YAQMC-windows-x64-setup\.exe/);
  assert.match(sums, /build-info-windows-x64\.json/);
  assert.doesNotMatch(sums, /win-unpacked/);
  assert.throws(
    () =>
      stageElectronArtifacts({
        os: 'windows',
        arch: 'x64',
        sourceDir: root,
        buildInfo: {
          target: 'x86_64-pc-windows-msvc',
          profile: 'ci-release',
          lto: 'thin',
          codegenUnits: 8,
          bundles: ['nsis', 'portable'],
        },
      }),
    /refusing to overwrite non-empty Electron package directory/,
  );
});

test('ARM64 packages do not advertise the x64 compatibility feed in their checksums', () => {
  for (const [platform, feed] of [
    ['windows', 'latest.yml'],
    ['linux', 'latest-linux.yml'],
  ]) {
    const root = mkdtempSync(path.join(os.tmpdir(), 'yaqmc-arm64-stage-'));
    const target = { os: platform, arch: 'arm64' };
    const artifacts = electronArtifactNames(target);
    for (const name of [...artifacts, feed]) writeFileSync(path.join(root, name), name);
    const dest = stageElectronArtifacts({ ...target, sourceDir: root });
    const sums = readFileSync(path.join(dest, `SHA256SUMS-electron-${platform}-arm64.txt`), 'utf8');
    assert.deepEqual(
      sums
        .trim()
        .split('\n')
        .map((line) => line.split('  ')[1]),
      artifacts,
    );
  }
});

test('CI uses the Electron package job as the only desktop package path', () => {
  const workflow = readFileSync(WORKFLOW, 'utf8');
  assert.match(workflow, /^ {2}electron-package-matrix:/m);
  assert.match(workflow, /^ {2}electron-package:/m);
  assert.doesNotMatch(workflow, /^ {2}package:/m);
  assert.doesNotMatch(workflow, /node scripts\/ci\/package-native\.mjs/);
  assert.match(workflow, /node scripts\/ci\/package-electron\.mjs/);
  assert.match(workflow, /node scripts\/ci\/select-electron-package-matrix\.mjs/);
  const packageMatrixJob =
    workflow.split(/^ {2}electron-package-matrix:/m)[1]?.split(/^ {2}[a-z]/m)[0] ?? '';
  assert.match(packageMatrixJob, /if: github\.event_name == 'workflow_dispatch'/);
  assert.match(
    workflow,
    /YAQMC-electron-\$\{\{ matrix\.os \}\}-\$\{\{ matrix\.arch \}\}-\$\{\{ github\.sha \}\}/,
  );
  const electronJob = workflow.split(/^ {2}electron-package:/m)[1]?.split(/^ {2}[a-z]/m)[0] ?? '';
  assert.match(electronJob, /YAQMC_PREBUILT_FRONTEND: '1'/);
  assert.match(electronJob, /continue-on-error:\s*false/);
  assert.match(electronJob, /setup-packaging/);
  assert.doesNotMatch(electronJob, /qm-api-rs-token:/);
  assert.doesNotMatch(electronJob, /secrets\.QM_API_RS_TOKEN/);
  assert.doesNotMatch(electronJob, /webkit/i);
  assert.match(electronJob, /libasound2-dev rpm fakeroot/);
  assert.match(electronJob, /node scripts\/ci\/stage-linux-tester\.mjs/);
  assert.match(electronJob, /--identity-only/);
  assert.match(electronJob, /YAQMC-linux-x64-tester-\$\{\{ github\.sha \}\}/);
  assert.match(readFileSync(SCRIPT, 'utf8'), /'--publish', 'never'/);
  assert.doesNotMatch(electronJob, /--publish always/);
  assert.doesNotMatch(workflow, /autoDownload:\s*true/);
});

test('macOS packages build dmg and zip per architecture and are ad-hoc signed unless releasing', () => {
  const unsigned = electronBuilderArgs({ os: 'macos', arch: 'arm64' });
  assert.ok(unsigned.includes('--mac'));
  assert.ok(unsigned.includes('dmg'));
  assert.ok(unsigned.includes('zip'));
  assert.ok(unsigned.includes('--arm64'));
  assert.ok(unsigned.includes('--config.mac.identity=-'));
  assert.ok(unsigned.includes('--config.mac.hardenedRuntime=false'));
  assert.ok(unsigned.includes('--config.mac.notarize=false'));
  assert.equal(unsigned[3], 'electron-builder.yml');
  assert.deepEqual(unsigned.slice(-2), ['--publish', 'never']);

  const signed = electronBuilderArgs({ os: 'macos', arch: 'x64', requireSigning: true });
  assert.equal(signed[3], 'electron-builder.release.yml');
  assert.ok(!signed.some((arg) => arg.startsWith('--config.mac.')));
  assert.ok(signed.includes('--x64'));

  assert.deepEqual(electronArtifactNames({ os: 'macos', arch: 'x64' }), [
    'YAQMC-macos-x64.dmg',
    'YAQMC-macos-x64.zip',
  ]);
});

test('macOS cross-compilation follows the host architecture', () => {
  for (const hostArch of ['x64', 'arm64']) {
    assert.equal(isElectronCoreCross({ os: 'macos', arch: hostArch, hostArch }), false);
    const arch = hostArch === 'x64' ? 'arm64' : 'x64';
    assert.equal(isElectronCoreCross({ os: 'macos', arch, hostArch }), true);
  }
  assert.equal(isElectronCoreCross({ os: 'macos', arch: process.arch }), false);
});

test('compile steps cannot inherit Apple signing or notarization credentials', () => {
  const env = packagingBuildEnvironment({
    PATH: 'toolchain',
    CSC_LINK: 'developer-id.p12',
    CSC_KEY_PASSWORD: 'secret',
    APPLE_API_KEY: '/tmp/AuthKey.p8',
    APPLE_API_KEY_ID: 'KEYID',
    APPLE_API_ISSUER: 'issuer',
  });
  assert.deepEqual(Object.keys(env), ['PATH']);
});
