// Writes target/release/bundle/nsis/latest.json for the in-app updater (upload it to the GitHub release with the installer).
// Run after `tauri build` with TAURI_SIGNING_PRIVATE_KEY set, which writes the installer's .sig file.
import {readFileSync, writeFileSync} from 'node:fs';

const {version} = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url)));
const dir = new URL('../../target/release/bundle/nsis/', import.meta.url);
const exe = `WinWatch_${version}_x64-setup.exe`;
const signature = readFileSync(new URL(`${exe}.sig`, dir), 'utf8').trim();
const latest = {
  version,
  notes: `WinWatch ${version}`,
  pub_date: new Date().toISOString(),
  platforms: {
    'windows-x86_64': {signature, url: `https://github.com/hzaid01/Disk-Monitor/releases/download/v${version}/${exe}`},
  },
};
writeFileSync(new URL('latest.json', dir), JSON.stringify(latest, null, 2) + '\n');
console.log(`latest.json written for v${version}`);
