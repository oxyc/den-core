// Record the Cargo features a binding build resolved for each workspace crate it links, beside its artifacts, so
// vendor.mjs can put them in SOURCE.json. Usage, with the build's own package and feature arguments:
//   node scripts/cargo-features.mjs <record.json> <module> <target> <cargo build selection...>
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));

/** The workspace crates `cargo build <selection>` links for `target`, each with its resolved features. */
export function cargoFeatures(target, selection) {
  // Uncoloured whatever CARGO_TERM_COLOR says: an escape around the `(*)` repeat marker would stay in the features.
  const tree = execFileSync('cargo', ['tree', '--color', 'never', '--locked', '-e', 'normal', '--target', target, '--prefix', 'none',
    '--format', '{p}|{f}', ...selection], { cwd: root, encoding: 'utf8' });
  const crates = {};
  for (const line of tree.split('\n')) {
    const match = /^(\S+) v\S+ \(([^)]+)\)\|(.*?)(?: \(\*\))?$/.exec(line);
    if (!match || !match[2].startsWith(root.replace(/\/$/, ''))) continue;
    crates[match[1]] = match[3] ? match[3].split(',').sort() : [];
  }
  return Object.fromEntries(Object.entries(crates).sort(([a], [b]) => a.localeCompare(b)));
}

export function record(file, module, target, selection) {
  const records = existsSync(file) ? JSON.parse(readFileSync(file, 'utf8')) : {};
  records[module] = { target, selection, crates: cargoFeatures(target, selection) };
  const sorted = Object.fromEntries(Object.entries(records).sort(([a], [b]) => a.localeCompare(b)));
  writeFileSync(file, JSON.stringify(sorted, null, 2) + '\n');
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [file, module, target, ...selection] = process.argv.slice(2);
  record(file, module, target, selection);
}
