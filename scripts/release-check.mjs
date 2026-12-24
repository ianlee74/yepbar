// Checks a finished build before it is published.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, readdirSync, readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

const ARTIFACT = "Yepbar-windows-latest-";

// A completed run can be obsolete by the time it gets the publication lock.
export function candidateVersion(source, head, artifacts) {
  if (source !== head || !artifacts.length) return "";
  const builds = artifacts.filter((a) => !a.expired && a.name.startsWith(ARTIFACT));
  if (builds.length !== 1) throw Error("Expected one Windows build");
  const version = builds[0].name.slice(ARTIFACT.length);
  if (!/^\d+\.\d+\.\d+$/.test(version)) throw Error("Unexpected release version");
  return version;
}

/** `files` maps each file name to its bytes. */
export function verifyAssets(version, files, repository = "ianlee74/yepbar") {
  const setup = `Yepbar-Setup-${version}.exe`;
  for (const name of [setup, setup + ".sig", "latest.json", "SHA256SUMS.txt"]) if (!files[name]) throw Error("Missing " + name);
  const latest = JSON.parse(files["latest.json"]);
  const windows = latest.platforms["windows-x86_64"];
  if (latest.version !== version) throw Error("Incorrect updater version");
  if (windows.url !== `https://github.com/${repository}/releases/download/v${version}/${setup}`) throw Error("Updater references the wrong download");
  if (!windows.signature || windows.signature !== String(files[setup + ".sig"]).trim()) throw Error("Updater signature does not match");
  const sum = createHash("sha256").update(files[setup]).digest("hex");
  if (!String(files["SHA256SUMS.txt"]).includes(`${sum}  ${setup}`)) throw Error("Checksum does not match");
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { GITHUB_REPOSITORY, RUN_ID, SOURCE_SHA, GITHUB_OUTPUT, VERSION } = process.env;
  if (process.argv[2] === "assets") {
    verifyAssets(VERSION, Object.fromEntries(readdirSync("packages").map((f) => [f, readFileSync("packages/" + f)])), GITHUB_REPOSITORY);
  } else {
    const api = (route) => JSON.parse(execFileSync("gh", ["api", "repos/" + GITHUB_REPOSITORY + "/" + route], { encoding: "utf8" }));
    const version = candidateVersion(SOURCE_SHA, api("commits/main").sha, api("actions/runs/" + RUN_ID + "/artifacts").artifacts);
    console.log(version ? "Releasing " + version : "No release needed or candidate superseded");
    appendFileSync(GITHUB_OUTPUT, "version=" + version + "\n");
  }
}
