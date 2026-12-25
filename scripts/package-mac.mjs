// Collects a finished Mac build into release/: the disk image, its checksum and, for a release, the signed update files.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

/** One app runs on both kinds of Mac, so both get the same file. */
export function macUpdateFile(version, signature, repository, now = new Date()) {
  const url = `https://github.com/${repository}/releases/download/v${version}/Yepbar-${version}-mac.app.tar.gz`;
  const file = { signature: signature.trim(), url };
  return { version, notes: `https://github.com/${repository}/releases/tag/v${version}`, pub_date: now.toISOString(), platforms: { "darwin-aarch64": file, "darwin-x86_64": file } };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const version = /\[workspace\.package\]\r?\nversion = "([^"]+)"/.exec(readFileSync("Cargo.toml", "utf8"))[1];
  const from = join(process.env.CARGO_TARGET_DIR ?? "target", "universal-apple-darwin/release/bundle");
  const built = readdirSync(join(from, "dmg")).filter((f) => f.startsWith(`Yepbar_${version}_`) && f.endsWith(".dmg"));
  if (built.length !== 1) throw Error(`Expected one disk image for ${version}, found ${built.length}`);
  const dmg = `Yepbar-${version}-mac.dmg`;
  const bytes = readFileSync(join(from, "dmg", built[0]));
  rmSync("release", { recursive: true, force: true });
  mkdirSync("release");
  writeFileSync(join("release", dmg), bytes);
  writeFileSync("release/SHA256SUMS-mac.txt", `${createHash("sha256").update(bytes).digest("hex")}  ${dmg}\n`);
  if (process.argv.includes("--release")) {
    const update = join(from, "macos/Yepbar.app.tar.gz");
    if (!existsSync(update + ".sig")) throw Error("A release needs the update key. See docs/releasing.md.");
    const signature = readFileSync(update + ".sig", "utf8");
    writeFileSync(`release/Yepbar-${version}-mac.app.tar.gz`, readFileSync(update));
    writeFileSync("release/latest-mac.json", JSON.stringify(macUpdateFile(version, signature, process.env.GITHUB_REPOSITORY ?? "ianlee74/yepbar"), null, 2) + "\n");
  }
  console.log(readdirSync("release").join("\n"));
}
