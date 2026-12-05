// Builds the portable edition: a zip with LiveWall.exe, the renderer, the
// bundled wallpapers and a marker that keeps all data in .\data.
//
// Usage: node scripts/package-portable.mjs [--skip-build]
// Output: release/LiveWall-<version>-portable-x64.zip
//
// On Linux/macOS the app is cross-compiled with cargo-xwin.

import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { deflateRawSync } from "node:zlib";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const target = "x86_64-pc-windows-msvc";
const cross = process.platform !== "win32";
const skipBuild = process.argv.includes("--skip-build");
const version = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;

function run(command, args) {
  console.log(`> ${command} ${args.join(" ")}`);
  const result = spawnSync(command, args, { cwd: root, stdio: "inherit", shell: process.platform === "win32" });
  if (result.status !== 0) process.exit(result.status ?? 1);
}

if (!skipBuild) {
  run("node", ["scripts/build-renderer.mjs"]);
  const tauriArgs = ["tauri", "build", "--no-bundle"];
  if (cross) tauriArgs.push("--runner", "cargo-xwin", "--target", target);
  run("npx", tauriArgs);
}

const candidates = [join(root, "target", "release", "livewall.exe"), join(root, "target", target, "release", "livewall.exe")];
const appExe = candidates
  .filter((path) => existsSync(path))
  .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
if (!appExe) {
  console.error("livewall.exe not found. Build the app first (or drop --skip-build).");
  process.exit(1);
}
const rendererExe = join(root, "src-tauri", "binaries", `livewall-renderer-${target}.exe`);
if (!existsSync(rendererExe)) {
  console.error("The renderer sidecar is missing. Run: node scripts/build-renderer.mjs");
  process.exit(1);
}

// ---------------------------------------------------------------- zip writer

const CRC_TABLE = new Uint32Array(256).map((_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});

function crc32(buffer) {
  let crc = 0xffffffff;
  for (const byte of buffer) crc = CRC_TABLE[(crc ^ byte) & 0xff] ^ (crc >>> 8);
  return (crc ^ 0xffffffff) >>> 0;
}

function dosTime(date) {
  const time = (date.getHours() << 11) | (date.getMinutes() << 5) | Math.floor(date.getSeconds() / 2);
  const day = ((date.getFullYear() - 1980) << 9) | ((date.getMonth() + 1) << 5) | date.getDate();
  return { time, day };
}

function createZip(entries) {
  const locals = [];
  const centrals = [];
  let offset = 0;
  const { time, day } = dosTime(new Date());
  for (const { name, data } of entries) {
    const nameBuffer = Buffer.from(name, "utf8");
    const compressed = deflateRawSync(data, { level: 9 });
    const useDeflate = compressed.length < data.length;
    const body = useDeflate ? compressed : data;
    const crc = crc32(data);

    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6); // UTF-8 names
    local.writeUInt16LE(useDeflate ? 8 : 0, 8);
    local.writeUInt16LE(time, 10);
    local.writeUInt16LE(day, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(body.length, 18);
    local.writeUInt32LE(data.length, 22);
    local.writeUInt16LE(nameBuffer.length, 26);
    local.writeUInt16LE(0, 28);
    locals.push(local, nameBuffer, body);

    const central = Buffer.alloc(46);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0x0800, 8);
    central.writeUInt16LE(useDeflate ? 8 : 0, 10);
    central.writeUInt16LE(time, 12);
    central.writeUInt16LE(day, 14);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(body.length, 20);
    central.writeUInt32LE(data.length, 24);
    central.writeUInt16LE(nameBuffer.length, 28);
    central.writeUInt32LE(offset, 42);
    centrals.push(central, nameBuffer);

    offset += local.length + nameBuffer.length + body.length;
  }
  const centralSize = centrals.reduce((sum, b) => sum + b.length, 0);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(entries.length, 8);
  end.writeUInt16LE(entries.length, 10);
  end.writeUInt32LE(centralSize, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, ...centrals, end]);
}

// ---------------------------------------------------------------- package

function walk(dir) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    return entry.isDirectory() ? walk(path) : [path];
  });
}

const folder = `LiveWall-${version}-portable`;
const readme = [
  `LiveWall ${version} — portable edition`,
  "",
  "Run LiveWall.exe. Settings, the library, thumbnails and logs are kept in",
  "the data folder next to it, so the whole folder can live on a USB drive.",
  "Delete portable.flag to use the normal per-user locations instead.",
  "",
  "Requirements: Windows 10 (1809 or later) or Windows 11, and the Microsoft",
  "Edge WebView2 Runtime (included with Windows 11 and current Windows 10).",
  "",
].join("\r\n");

const entries = [
  { name: `${folder}/LiveWall.exe`, data: readFileSync(appExe) },
  { name: `${folder}/livewall-renderer.exe`, data: readFileSync(rendererExe) },
  { name: `${folder}/portable.flag`, data: Buffer.from("LiveWall portable mode\r\n") },
  { name: `${folder}/README.txt`, data: Buffer.from(readme) },
  ...walk(join(root, "wallpapers")).map((path) => ({
    name: `${folder}/wallpapers/${relative(join(root, "wallpapers"), path).split(/[\\/]/).join("/")}`,
    data: readFileSync(path),
  })),
];

const outDir = join(root, "release");
mkdirSync(outDir, { recursive: true });
const output = join(outDir, `LiveWall-${version}-portable-x64.zip`);
writeFileSync(output, createZip(entries));
console.log(`portable package: ${output} (${(statSync(output).size / 1048576).toFixed(1)} MB)`);
