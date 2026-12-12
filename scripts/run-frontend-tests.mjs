#!/usr/bin/env node
/**
 * Runs every frontend unit test script (src/**\/__tests__/*.test.ts[x]).
 *
 * The tests are standalone tsx scripts that exit non-zero on failure, so
 * this runner just executes each one and reports a summary. Usage:
 *   npm test                         # all tests
 *   npm test -- accountSort tagUtils # only files whose path contains a filter
 */
import { spawnSync } from 'node:child_process';
import { existsSync, readdirSync, statSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

// Keep in sync with the version used by CI. Not in package.json on purpose,
// so adding the runner did not require regenerating package-lock.json.
const TSX_VERSION = '4.23.15';

const root = fileURLToPath(new URL('..', import.meta.url));
const filters = process.argv.slice(2);

function findTests(dir) {
    const out = [];
    for (const name of readdirSync(dir)) {
        const full = join(dir, name);
        if (statSync(full).isDirectory()) {
            if (name === 'node_modules') continue;
            out.push(...findTests(full));
        } else if (/\.test\.tsx?$/.test(name) && full.split(sep).includes('__tests__')) {
            out.push(full);
        }
    }
    return out.sort();
}

const tests = findTests(join(root, 'src')).filter(
    (file) => filters.length === 0 || filters.some((f) => file.includes(f)),
);

if (tests.length === 0) {
    console.error('No frontend tests matched.');
    process.exit(1);
}

const localTsx = join(root, 'node_modules', '.bin', process.platform === 'win32' ? 'tsx.cmd' : 'tsx');
const [cmd, baseArgs] = existsSync(localTsx)
    ? [localTsx, []]
    : [process.platform === 'win32' ? 'npx.cmd' : 'npx', ['--yes', `tsx@${TSX_VERSION}`]];

const failed = [];
for (const file of tests) {
    const rel = relative(root, file);
    const started = Date.now();
    const result = spawnSync(cmd, [...baseArgs, file], {
        cwd: root,
        encoding: 'utf8',
        timeout: 120_000,
        shell: process.platform === 'win32',
    });
    const ms = Date.now() - started;
    if (result.status === 0) {
        console.log(`✓ ${rel} (${ms} ms)`);
    } else {
        failed.push(rel);
        console.log(`✗ ${rel} (${ms} ms)`);
        const output = `${result.stdout ?? ''}${result.stderr ?? ''}`.trim();
        if (output) console.log(output.split('\n').map((l) => `    ${l}`).join('\n'));
        if (result.error) console.log(`    ${result.error.message}`);
    }
}

console.log(`\n${tests.length - failed.length}/${tests.length} test files passed.`);
if (failed.length > 0) {
    console.log(`Failed:\n${failed.map((f) => `  - ${f}`).join('\n')}`);
    process.exit(1);
}
