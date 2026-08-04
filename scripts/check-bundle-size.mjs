import { readFile, stat } from 'node:fs/promises';

const MAX_STARTUP_BYTES = 350 * 1024;
const root = new URL('../', import.meta.url);
const manifestUrl = new URL('dist/.vite/manifest.json', root);
const manifest = JSON.parse(await readFile(manifestUrl, 'utf8'));
const entry = Object.values(manifest).find((chunk) => chunk.isEntry);

if (!entry?.file) {
    throw new Error('Vite manifest does not contain a startup entry');
}

const entryUrl = new URL(`dist/${entry.file}`, root);
const { size } = await stat(entryUrl);
const kibibytes = (size / 1024).toFixed(1);

if (size > MAX_STARTUP_BYTES) {
    throw new Error(
        `Startup bundle is ${kibibytes} KiB, exceeding the ${MAX_STARTUP_BYTES / 1024} KiB budget. Keep heavy features lazy-loaded.`
    );
}

console.log(`Startup bundle: ${kibibytes} KiB / ${MAX_STARTUP_BYTES / 1024} KiB budget`);
