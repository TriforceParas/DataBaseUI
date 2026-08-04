import { readFile, writeFile } from 'node:fs/promises';

const version = process.argv[2];
if (!version || !/^\d+\.\d+\.\d+(?:-[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?$/.test(version)) {
    console.error('Usage: bun scripts/sync-version.mjs <semver>');
    process.exit(2);
}

const files = {
    packageJson: new URL('../package.json', import.meta.url),
    tauriConfig: new URL('../src-tauri/tauri.conf.json', import.meta.url),
    cargoToml: new URL('../src-tauri/Cargo.toml', import.meta.url),
    cargoLock: new URL('../src-tauri/Cargo.lock', import.meta.url),
};

const replaceOnce = (text, pattern, replacement, label) => {
    if (!pattern.test(text)) {
        throw new Error(`Could not update ${label}`);
    }
    return text.replace(pattern, replacement);
};

const [packageJson, tauriConfig, cargoToml, cargoLock] = await Promise.all([
    readFile(files.packageJson, 'utf8'),
    readFile(files.tauriConfig, 'utf8'),
    readFile(files.cargoToml, 'utf8'),
    readFile(files.cargoLock, 'utf8'),
]);

const updatedPackage = replaceOnce(packageJson, /("version"\s*:\s*)"[^"]+"/, `$1"${version}"`, 'package.json');
const updatedTauri = replaceOnce(tauriConfig, /("version"\s*:\s*)"[^"]+"/, `$1"${version}"`, 'tauri.conf.json');
const updatedCargo = replaceOnce(
    cargoToml,
    /(\[package\][\s\S]*?\nversion\s*=\s*)"[^"]+"/,
    `$1"${version}"`,
    'Cargo.toml'
);
const updatedLock = replaceOnce(
    cargoLock,
    /(\[\[package\]\]\nname = "app"\nversion = )"[^"]+"/,
    `$1"${version}"`,
    'Cargo.lock'
);

// Parse the JSON after replacement so malformed manifests fail before writes.
JSON.parse(updatedPackage);
JSON.parse(updatedTauri);

await Promise.all([
    writeFile(files.packageJson, updatedPackage),
    writeFile(files.tauriConfig, updatedTauri),
    writeFile(files.cargoToml, updatedCargo),
    writeFile(files.cargoLock, updatedLock),
]);

console.log(`Synchronized DB+ release version ${version}`);
