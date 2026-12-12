#!/usr/bin/env node
/**
 * Recomputes the "Rows" and "Done" columns of the summary table in
 * docs/migration/FEATURE_TRACKER.md from the status of every row, so the counts cannot drift.
 *
 *   node scripts/migration-summary.mjs          rewrite the table in place
 *   node scripts/migration-summary.mjs --check  exit 1 if the table is out of date
 */
import { readFileSync, writeFileSync } from 'node:fs';

const FILE = new URL('../docs/migration/FEATURE_TRACKER.md', import.meta.url);
const text = readFileSync(FILE, 'utf8');
const lines = text.split('\n');

// Section headings in document order (everything after "## Summary").
const sections = [];
let current = null;
for (const line of lines) {
    const heading = /^## (.+)$/.exec(line);
    if (heading) {
        current = heading[1].startsWith('Summary') ? null : { title: heading[1], rows: 0, done: 0 };
        if (current) sections.push(current);
        continue;
    }
    if (!current) continue;
    const idPattern = current.title.startsWith('Appendix') ? '[a-z]+(?:_[a-z]+)+' : '[A-Za-z0-9]+(?:-[A-Za-z0-9]+)+';
    const row = new RegExp(`^\\| (${idPattern}) \\|(.*)\\|\\s*$`).exec(line);
    if (!row) continue;
    const cells = row[2].split('|').map((cell) => cell.trim());
    current.rows += 1;
    if (cells[cells.length - 1] === 'Done') current.done += 1;
}

const area = (title) =>
    title.startsWith('Appendix')
        ? 'Backend command mapping'
        : title.replace(/\s*\(.*\)\s*$/, '').replace(/^\w+\.\s*/, '');
const byArea = new Map(sections.map((section) => [area(section.title), section]));

let changed = false;
const output = lines.map((line) => {
    const row = /^\| (.+?)\s+\| +(\d+) \| +(\d+) \|$/.exec(line);
    if (!row) return line;
    const section = byArea.get(
        row[1]
            .replace(/\s*\(appendix\)\s*$/, '')
            .replace(/^\w+\.\s*/, '')
            .trim()
    );
    if (!section) return line;
    const next = `| ${row[1].padEnd(34)} | ${String(section.rows).padStart(4)} | ${String(section.done).padStart(4)} |`;
    if (next !== line) changed = true;
    return next;
});

const total = sections.reduce((sum, s) => ({ rows: sum.rows + s.rows, done: sum.done + s.done }), { rows: 0, done: 0 });
if (process.argv.includes('--check')) {
    if (changed) {
        console.error('FEATURE_TRACKER.md summary is out of date; run `node scripts/migration-summary.mjs`.');
        process.exit(1);
    }
} else if (changed) {
    writeFileSync(FILE, output.join('\n'));
}
console.log(`${total.done} of ${total.rows} rows Done` + (changed ? ' (summary updated)' : ''));
