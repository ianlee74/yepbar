// The version lives in Cargo.toml and is repeated in Cargo.lock. Everything else reads it from there.
import { readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

export function setToml(text, version) {
  const next = text.replace(/(\[workspace\.package\]\r?\nversion = ")[^"]+"/, `$1${version}"`);
  if (!next.includes(`version = "${version}"`)) throw Error("No workspace version in Cargo.toml");
  return next;
}
export const setLock = (text, version) => text.replace(/(name = "yepbar[a-z-]*"\r?\nversion = ")[^"]+"/g, `$1${version}"`);

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const version = process.argv[2] ?? "";
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error("Give a version such as 1.2.3");
  writeFileSync("Cargo.toml", setToml(readFileSync("Cargo.toml", "utf8"), version));
  writeFileSync("Cargo.lock", setLock(readFileSync("Cargo.lock", "utf8"), version));
}
