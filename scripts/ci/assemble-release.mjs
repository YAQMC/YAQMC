import { existsSync, readdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

import { assembleElectronRelease, electronReleaseNotes } from './assemble-electron-release.mjs';
import { ELECTRON_PACKAGE_TARGETS } from './select-electron-package-matrix.mjs';
import { electronArtifactNames } from './package-electron.mjs';

export const RELEASE_NOTES_NAME = 'RELEASE-NOTES.md';

function parseArgs(argv) {
  const options = {};
  for (let index = 0; index < argv.length; index += 1) {
    const name = argv[index];
    const value = argv[index + 1];
    if (!name.startsWith('--') || !value) throw new Error(`invalid argument: ${name}`);
    options[name.slice(2)] = value;
    index += 1;
  }
  return options;
}

function demoteHeadings(markdown) {
  return markdown.trim().replace(/^#/gmu, '##');
}

export function combinedReleaseNotes({ macosNotarized = false } = {}) {
  return `# YAQMC 发布说明 / Release notes\n\n${demoteHeadings(
    electronReleaseNotes({ macosNotarized }),
  )}\n`;
}

export function verifyDesktopReleaseTargets(sourceDir, expectedCommit, targets = 'all') {
  if (!['all', 'windows', 'linux', 'macos'].includes(targets)) {
    throw new Error('Invalid release targets');
  }
  for (const target of ELECTRON_PACKAGE_TARGETS.filter(
    (entry) => targets === 'all' || entry.os === targets,
  )) {
    const directory = path.join(
      sourceDir,
      `YAQMC-electron-${target.os}-${target.arch}-${expectedCommit}`,
    );
    for (const name of electronArtifactNames(target)) {
      if (!existsSync(path.join(directory, name))) {
        throw new Error(`Missing required release artifact: ${name}`);
      }
    }
    // macOS has no in-place update channel, so it publishes no updater feed.
    if (target.arch === 'x64' && target.os !== 'macos') {
      const feed = target.os === 'windows' ? 'latest.yml' : 'latest-linux.yml';
      if (!existsSync(path.join(directory, feed))) throw new Error(`Missing updater feed: ${feed}`);
    }
    if (target.os === 'windows') {
      const metadata = `updater-windows-${target.arch}.yml`;
      if (!existsSync(path.join(directory, metadata)))
        throw new Error(`Missing updater feed: ${metadata}`);
    }
  }
}

export function assembleRelease({
  electronSourceDir,
  correspondingSourceDir,
  destDir,
  expectedCommit,
  targets = 'all',
  macosNotarized = false,
}) {
  verifyDesktopReleaseTargets(electronSourceDir, expectedCommit, targets);
  const electron = assembleElectronRelease({
    sourceDir: electronSourceDir,
    correspondingSourceDir,
    destDir,
    macosNotarized,
  });
  if (electron.releaseCommit !== expectedCommit) {
    throw new Error('Electron release assets do not match the expected release commit');
  }
  const notesPath = path.join(destDir, RELEASE_NOTES_NAME);
  if (existsSync(notesPath)) throw new Error(`duplicate release file ${RELEASE_NOTES_NAME}`);
  writeFileSync(notesPath, combinedReleaseNotes({ macosNotarized }));
  return { electron, files: readdirSync(destDir).sort() };
}

const invokedDirectly =
  Boolean(process.argv[1]) && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invokedDirectly) {
  const options = parseArgs(process.argv.slice(2));
  for (const required of ['electron-from', 'source-from', 'to', 'commit']) {
    if (!options[required]) throw new Error(`assemble-release requires --${required}`);
  }
  const result = assembleRelease({
    electronSourceDir: path.resolve(options['electron-from']),
    correspondingSourceDir: path.resolve(options['source-from']),
    destDir: path.resolve(options.to),
    expectedCommit: options.commit,
    targets: options.targets || 'all',
    macosNotarized: process.env.YAQMC_MACOS_SIGNING === 'true',
  });
  process.stdout.write(`${JSON.stringify(result, null, 2)}\n`);
}
