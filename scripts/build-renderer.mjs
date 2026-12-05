// Builds livewall-renderer.exe and places it where Tauri expects its
// sidecar: src-tauri/binaries/livewall-renderer-<target-triple>.exe.
//
// Usage: node scripts/build-renderer.mjs [--debug] [--target <triple>]
// On Linux/macOS the build is cross-compiled with cargo-xwin.

import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2);
const debug = args.includes("--debug");
const targetIndex = args.indexOf("--target");
const target = targetIndex >= 0 ? args[targetIndex + 1] : "x86_64-pc-windows-msvc";
const cross = process.platform !== "win32";

const cargoArgs = [
  ...(cross ? ["xwin", "build"] : ["build"]),
  "-p",
  "livewall-renderer",
  "--target",
  target,
  ...(debug ? [] : ["--release"]),
];
console.log(`> cargo ${cargoArgs.join(" ")}`);
const result = spawnSync("cargo", cargoArgs, { cwd: root, stdio: "inherit" });
if (result.status !== 0) {
  process.exit(result.status ?? 1);
}

const built = join(root, "target", target, debug ? "debug" : "release", "livewall-renderer.exe");
const destination = join(root, "src-tauri", "binaries", `livewall-renderer-${target}.exe`);
mkdirSync(dirname(destination), { recursive: true });
copyFileSync(built, destination);
console.log(`sidecar ready: ${destination}`);
