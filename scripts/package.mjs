// Collects a finished build into release/: the installer, its checksum and, for a release, the signed update file.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

export function updateFile(version, signature, repository, now = new Date()) {
  const url = `https://github.com/${repository}/releases/download/v${version}/Yepbar-Setup-${version}.exe`;
  return { version, notes: `https://github.com/${repository}/releases/tag/v${version}`, pub_date: now.toISOString(), platforms: { "windows-x86_64": { signature: signature.trim(), url } } };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const release = process.argv.includes("--release");
  const version = /\[workspace\.package\]\r?\nversion = "([^"]+)"/.exec(readFileSync("Cargo.toml", "utf8"))[1];
  const from = join(process.env.CARGO_TARGET_DIR ?? "target", "release/bundle/nsis");
  const built = readdirSync(from).filter((f) => f.startsWith(`Yepbar_${version}_`) && f.endsWith("-setup.exe"));
  if (built.length !== 1) throw Error(`Expected one installer for ${version}, found ${built.length}`);
  const setup = `Yepbar-Setup-${version}.exe`;
  const bytes = readFileSync(join(from, built[0]));
  rmSync("release", { recursive: true, force: true });
  mkdirSync("release");
  writeFileSync(join("release", setup), bytes);
  writeFileSync("release/SHA256SUMS.txt", `${createHash("sha256").update(bytes).digest("hex")}  ${setup}\n`);
  if (release) {
    const { pubkey } = JSON.parse(readFileSync("app/src-tauri/tauri.conf.json", "utf8")).plugins.updater;
    const sig = join(from, built[0] + ".sig");
    if (!pubkey || !existsSync(sig)) throw Error("A release needs the update key. See docs/releasing.md.");
    const signature = readFileSync(sig, "utf8");
    writeFileSync(join("release", setup + ".sig"), signature);
    writeFileSync("release/latest.json", JSON.stringify(updateFile(version, signature, process.env.GITHUB_REPOSITORY ?? "ianlee74/yepbar"), null, 2) + "\n");
  }
  console.log(readdirSync("release").join("\n"));
}
