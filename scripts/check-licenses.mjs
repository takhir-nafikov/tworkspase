import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import path from 'node:path';

const allowed = new Set([
  '0BSD', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', 'CC0-1.0',
  'CDLA-Permissive-2.0', 'ISC', 'MIT', 'MIT-0', 'Unicode-3.0',
  'Unlicense', 'Zlib',
]);

// Existing Tauri dependency graph entries recorded as MPL-2.0. This exception
// records the current graph; it does not replace the release notice/source review.
const knownCopyleft = new Set([
  'cssparser@0.37.0', 'cssparser@0.38.0', 'cssparser-macros@0.7.1',
  'dtoa-short@0.3.5', 'option-ext@0.2.0', 'selectors@0.38.0',
  'selectors@0.41.0',
]);

function licenseOptions(expression) {
  if (typeof expression !== 'string' || !expression.trim()) return [];
  const tokens = expression.replaceAll('/', ' OR ').match(/\(|\)|\bAND\b|\bOR\b|\bWITH\b|[A-Za-z0-9][A-Za-z0-9.+-]*/gi) ?? [];
  let cursor = 0;
  function factor() {
    if (tokens[cursor] === '(') {
      cursor++;
      const options = orExpression();
      if (tokens[cursor++] !== ')') throw new Error(`Invalid license expression: ${expression}`);
      return options;
    }
    const id = tokens[cursor++];
    if (!id || ['AND', 'OR', 'WITH', ')'].includes(id.toUpperCase())) throw new Error(`Invalid license expression: ${expression}`);
    if (tokens[cursor]?.toUpperCase() === 'WITH') cursor += 2;
    return [[id]];
  }
  function andExpression() {
    let options = factor();
    while (tokens[cursor]?.toUpperCase() === 'AND') {
      cursor++;
      const right = factor();
      options = options.flatMap((left) => right.map((licenses) => [...left, ...licenses]));
    }
    return options;
  }
  function orExpression() {
    let options = andExpression();
    while (tokens[cursor]?.toUpperCase() === 'OR') {
      cursor++;
      options = [...options, ...andExpression()];
    }
    return options;
  }
  const options = orExpression();
  if (cursor !== tokens.length) throw new Error(`Invalid license expression: ${expression}`);
  return options;
}

function hasAllowedOption(expression) {
  try {
    return licenseOptions(expression).some((option) => option.every((license) => allowed.has(license)));
  } catch {
    return false;
  }
}

const issues = [];
const warnings = [];
const metadata = JSON.parse(execFileSync('cargo', ['metadata', '--format-version', '1', '--locked'], { encoding: 'utf8', maxBuffer: 40 * 1024 * 1024 }));
const nodes = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
const reachable = new Set();
const stack = [...metadata.workspace_members];
while (stack.length) {
  const id = stack.pop();
  if (reachable.has(id)) continue;
  reachable.add(id);
  for (const dependency of nodes.get(id)?.deps ?? []) stack.push(dependency.pkg);
}
const workspace = new Set(metadata.workspace_members);
let rustCount = 0;
for (const pkg of metadata.packages) {
  if (!reachable.has(pkg.id) || workspace.has(pkg.id)) continue;
  rustCount++;
  const key = `${pkg.name}@${pkg.version}`;
  if (hasAllowedOption(pkg.license)) continue;
  if (knownCopyleft.has(key) && pkg.license === 'MPL-2.0') {
    warnings.push(`Recorded baseline: Rust ${key} (${pkg.license}); verify notices and source obligations before distribution`);
  } else {
    issues.push(`Rust ${key}: ${pkg.license ?? 'missing license metadata'}`);
  }
}

const lock = JSON.parse(readFileSync('package-lock.json', 'utf8'));
let npmCount = 0;
for (const [lockPath, locked] of Object.entries(lock.packages)) {
  if (!lockPath.startsWith('node_modules/')) continue;
  const manifestPath = path.join(lockPath, 'package.json');
  if (!existsSync(manifestPath)) continue; // Optional package for another platform.
  const manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  npmCount++;
  const license = typeof manifest.license === 'string' ? manifest.license : manifest.license?.type ?? locked.license;
  if (!hasAllowedOption(license)) issues.push(`npm ${manifest.name ?? lockPath}@${manifest.version ?? locked.version}: ${license ?? 'missing license metadata'}`);
}

for (const warning of warnings) console.warn(`WARN ${warning}`);
for (const issue of issues) console.error(`ERROR ${issue}`);
console.log(`Checked ${rustCount} reachable Rust packages and ${npmCount} installed npm packages.`);
if (issues.length) process.exitCode = 1;
