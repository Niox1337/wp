#!/usr/bin/env node
"use strict";

const { spawnSync } = require("node:child_process");

const platform = `${process.platform}-${process.arch}`;
const scope = process.platform === "win32" ? "@niox1337/" : "";
const exe = process.platform === "win32" ? "wp.exe" : "wp";

let binary;
try {
  binary = require.resolve(`${scope}winc-wp-${platform}/bin/${exe}`);
} catch {
  console.error(
    `wp has no prebuilt binary for ${platform}.\n` +
      "Build it from source instead: cargo install --git https://github.com/Niox1337/wp",
  );
  process.exit(1);
}

const result = spawnSync(binary, process.argv.slice(2), { stdio: "inherit" });
if (result.error) {
  console.error(`wp could not start ${binary}: ${result.error.message}`);
  process.exit(1);
}
if (result.signal) {
  process.kill(process.pid, result.signal);
} else {
  process.exit(result.status);
}
