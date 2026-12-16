import { readFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');
const NUMBER = '(?:0|[1-9]\\d*)';
const RELEASE_VERSION = new RegExp(
  `^(${NUMBER})\\.(${NUMBER})\\.(${NUMBER})(?:-(alpha|beta|nightly|rc)\\.(${NUMBER}))?$`,
  'u',
);

export function releaseVersion(version) {
  if (typeof version !== 'string') throw new Error('Release version must be a string');
  if (!RELEASE_VERSION.test(version)) {
    throw new Error(`Release version must be x.y.z or x.y.z-{alpha,beta,nightly,rc}.n: ${version}`);
  }
  return { versionName: version };
}

export function assertReleaseTag(version, tag) {
  const expected = `v${version}`;
  if (tag !== expected) {
    throw new Error(`release tag ${tag} does not match canonical version ${expected}`);
  }
  return expected;
}

export function rootVersion(repoRoot = repositoryRoot) {
  const packageJson = JSON.parse(readFileSync(path.join(repoRoot, 'package.json'), 'utf8'));
  return releaseVersion(packageJson.version);
}

function parseArgs(argv) {
  const options = {};
  for (let index = 0; index < argv.length; index += 1) {
    const name = argv[index];
    if (!name.startsWith('--')) continue;
    options[name.slice(2)] = argv[index + 1];
    index += 1;
  }
  return options;
}

function main(argv) {
  const options = parseArgs(argv);
  const resolved = options.version ? releaseVersion(options.version) : rootVersion();
  if (options.tag) assertReleaseTag(resolved.versionName, options.tag);
  process.stdout.write(`${JSON.stringify(resolved)}\n`);
}

const invokedDirectly =
  Boolean(process.argv[1]) && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (invokedDirectly) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    process.stderr.write(`${error instanceof Error ? error.message : error}\n`);
    process.exitCode = 1;
  }
}
