#!/usr/bin/env node
// Usage: node npm/stage.mjs <version> <artifacts dir>
// The artifacts dir holds one folder per platform, named wp-<platform>-<arch>, with the binary inside.
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const platforms = [
  ["darwin", "arm64"],
  ["darwin", "x64"],
  ["linux", "x64"],
  ["linux", "arm64"],
  ["win32", "x64"],
  ["win32", "arm64"],
];

const [version, artifactsArg] = process.argv.slice(2);
if (!version || !artifactsArg) {
  console.error("usage: node npm/stage.mjs <version> <artifacts dir>");
  process.exit(2);
}

const npmDir = dirname(fileURLToPath(import.meta.url));
const root = resolve(npmDir, "..");
const artifacts = resolve(artifactsArg);
const dist = join(npmDir, "dist");

const cargo = readFileSync(join(root, "Cargo.toml"), "utf8");
const cargoVersion = /^version\s*=\s*"([^"]+)"/m.exec(cargo)?.[1];
if (cargoVersion !== version) {
  console.error(`version ${version} does not match Cargo.toml (${cargoVersion})`);
  process.exit(1);
}

const entry = JSON.parse(readFileSync(join(npmDir, "winc-wp", "package.json"), "utf8"));
const shared = {
  version,
  license: entry.license,
  repository: entry.repository,
  homepage: entry.homepage,
};
const docs = ["README.md", "LICENSE", "EXCEPTION.md"];

rmSync(dist, { recursive: true, force: true });

const optionalDependencies = {};
for (const [os, cpu] of platforms) {
  const folder = `winc-wp-${os}-${cpu}`;
  // npm refuses new unscoped names that end in win32-arm64.
  const name = folder === "winc-wp-win32-arm64" ? `@niox1337/${folder}` : folder;
  const exe = os === "win32" ? "wp.exe" : "wp";
  const source = join(artifacts, `wp-${os}-${cpu}`, exe);
  if (!existsSync(source)) {
    console.error(`missing artifact ${source}`);
    process.exit(1);
  }
  const dir = join(dist, folder);
  mkdirSync(join(dir, "bin"), { recursive: true });
  copyFileSync(source, join(dir, "bin", exe));
  chmodSync(join(dir, "bin", exe), 0o755);
  for (const doc of docs) copyFileSync(join(root, doc), join(dir, doc));
  const manifest = {
    name,
    description: `The ${os} ${cpu} binary of wp`,
    ...shared,
    os: [os],
    cpu: [cpu],
    files: ["bin", ...docs],
  };
  writeFileSync(join(dir, "package.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  optionalDependencies[name] = version;
}

const entryDir = join(dist, "winc-wp");
cpSync(join(npmDir, "winc-wp", "bin"), join(entryDir, "bin"), { recursive: true });
chmodSync(join(entryDir, "bin", "wp.js"), 0o755);
for (const doc of docs) copyFileSync(join(root, doc), join(entryDir, doc));
writeFileSync(
  join(entryDir, "package.json"),
  `${JSON.stringify({ ...entry, version, optionalDependencies }, null, 2)}\n`,
);
console.log(`staged ${platforms.length + 1} packages in ${dist}`);
