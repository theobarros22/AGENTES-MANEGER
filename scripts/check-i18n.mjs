#!/usr/bin/env node
/**
 * Fails when the UI uses a translation key that src/locales/en.json does not
 * define. English is the fallback language, so a key missing there makes every
 * non-Chinese locale show the inline Chinese defaultValue (or the raw key).
 *
 * Also reports (without failing) how many English keys each locale is missing.
 * Usage: npm run check:i18n [-- --verbose]
 */
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const localesDir = join(root, 'src', 'locales');
const verbose = process.argv.includes('--verbose');

const flatten = (obj, prefix = '') =>
    Object.entries(obj).flatMap(([k, v]) =>
        v && typeof v === 'object' ? flatten(v, `${prefix}${k}.`) : [[`${prefix}${k}`, v]],
    );
const loadLocale = (code) => new Map(flatten(JSON.parse(readFileSync(join(localesDir, `${code}.json`), 'utf8'))));

const en = loadLocale('en');
const enPrefixes = new Set();
for (const key of en.keys()) {
    const parts = key.split('.');
    for (let i = 1; i < parts.length; i++) enPrefixes.add(parts.slice(0, i).join('.'));
}
const definedInEn = (key) => en.has(key) || enPrefixes.has(key);

function sourceFiles(dir) {
    const out = [];
    for (const name of readdirSync(dir)) {
        const full = join(dir, name);
        if (statSync(full).isDirectory()) {
            if (name !== '__tests__' && name !== 'locales') out.push(...sourceFiles(full));
        } else if (/\.(tsx?|jsx?)$/.test(name)) {
            out.push(full);
        }
    }
    return out;
}

// Literal keys only: t('a.b'), t("a.b", ...), i18n.t(`a.b`), i18nKey="a.b".
const callPattern = /\bt\(\s*['"`]([A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+)['"`]/g;
const transPattern = /i18nKey=["']([A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+)["']/g;

const missing = new Map();
for (const file of sourceFiles(join(root, 'src'))) {
    const text = readFileSync(file, 'utf8');
    for (const pattern of [callPattern, transPattern]) {
        for (const match of text.matchAll(pattern)) {
            const key = match[1];
            if (!definedInEn(key)) {
                const line = text.slice(0, match.index).split('\n').length;
                if (!missing.has(key)) missing.set(key, `${relative(root, file)}:${line}`);
            }
        }
    }
}

for (const file of readdirSync(localesDir).filter((f) => f.endsWith('.json') && f !== 'en.json').sort()) {
    const code = file.replace(/\.json$/, '');
    const locale = loadLocale(code);
    const absent = [...en.keys()].filter((k) => !locale.has(k));
    console.log(`${code.padEnd(6)} missing ${String(absent.length).padStart(4)} of ${en.size} English keys`);
    if (verbose && absent.length) console.log(absent.map((k) => `    ${k}`).join('\n'));
}

if (missing.size > 0) {
    console.error(`\n${missing.size} key(s) used in the UI are missing from src/locales/en.json:`);
    for (const [key, where] of missing) console.error(`  ${key}  (${where})`);
    process.exit(1);
}
console.log('\nAll translation keys used in the UI exist in en.json.');
