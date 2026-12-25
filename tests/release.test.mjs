import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";
import { macUpdateFile } from "../scripts/package-mac.mjs";
import { updateFile } from "../scripts/package.mjs";
import { candidateVersion, verifyAssets } from "../scripts/release-check.mjs";
import { collectChanges, FIRST, firstVersion, level, nextVersion } from "../scripts/release-plan.mjs";
import { setLock, setToml } from "../scripts/set-version.mjs";

const titled = (...titles) => titles.map((title) => ({ title }));

test("a batch takes just the highest bump, in any order", () => {
  const changes = titled("fix: search", "perf: startup", "feat(settings): shortcuts", "fix: keyboard");
  assert.equal(nextVersion("v1.2.7", changes), "1.3.0");
  assert.equal(nextVersion("v1.2.7", changes.reverse()), "1.3.0");
  assert.equal(nextVersion("v1.2.7", [...changes, ...titled("feat(core)!: new format")]), "2.0.0");
  assert.equal(level({ title: "refactor: storage", body: "Details\n\nBREAKING CHANGE: storage format" }), "major");
});

test("no release for empty or maintenance-only batches", () => {
  const quiet = titled("docs: a", "test: a", "chore(release): a", "ci: a", "build: a");
  assert.equal(nextVersion("v1.0.0", []), "");
  assert.equal(nextVersion("v1.0.0", quiet), "");
  assert.equal(nextVersion("v1.0.0", [...quiet, ...titled("Adjust sidebar")]), "1.0.1");
});

test("labels override one PR, and contradictory ones stop planning", () => {
  for (const value of ["patch", "none", "minor", "major"]) assert.equal(level({ title: "feat!: change", labels: ["enhancement", "release:" + value] }), value);
  assert.throws(() => level({ title: "fix: a", labels: ["release:minor", "release:patch"] }), /Conflicting/);
  assert.throws(() => nextVersion("nightly", []), /published/);
});

test("the first release happens only by hand", () => {
  assert.equal(firstVersion("push"), "");
  assert.equal(firstVersion("workflow_dispatch"), FIRST);
});

test("uses merged PR details once, else the commit", () => {
  const pr = { number: 23, merged_at: "2026-12-14", base: { ref: "main" }, title: "feat: add search", labels: [{ name: "release:patch" }] };
  const changes = collectChanges([{ sha: "a" }, { sha: "b" }, { sha: "c", message: "docs: readme\n\nDetails" }], (c) => (c.sha === "c" ? [{ ...pr, merged_at: null }] : [pr]));
  assert.deepEqual(changes.map((c) => c.title), ["feat: add search", "docs: readme"]);
  assert.equal(nextVersion("v1.0.0", changes), "1.0.1");
});

test("publishing needs a current, single candidate", () => {
  const build = { name: "Yepbar-windows-latest-1.1.0" };
  assert.equal(candidateVersion("A", "B", [build]), "");
  assert.equal(candidateVersion("A", "A", []), "");
  assert.equal(candidateVersion("A", "A", [build]), "1.1.0");
  assert.throws(() => candidateVersion("A", "A", [{ ...build, expired: true }]), /one Windows build/);
  assert.throws(() => candidateVersion("A", "A", [{ name: "Yepbar-windows-latest-abc" }]), /version/);
});

test("the update file, signature and checksum must match the installer", () => {
  const setup = "Yepbar-Setup-1.1.0.exe";
  const good = () => ({
    [setup]: "bytes", [setup + ".sig"]: "SIG\n", "latest.json": JSON.stringify(updateFile("1.1.0", "SIG\n", "ianlee74/yepbar")),
    "SHA256SUMS.txt": `${createHash("sha256").update("bytes").digest("hex")}  ${setup}\n`,
  });
  verifyAssets("1.1.0", good());
  assert.throws(() => verifyAssets("1.1.0", { ...good(), [setup]: "other" }), /Checksum/);
  assert.throws(() => verifyAssets("1.1.0", { ...good(), [setup + ".sig"]: "x" }), /signature/);
  assert.throws(() => verifyAssets("1.1.1", good()), /Missing/);
  assert.throws(() => verifyAssets("1.1.0", { ...good(), "latest.json": JSON.stringify(updateFile("1.1.0", "SIG", "someone/else")) }), /wrong download/);
});

test("one command sets the version everywhere", () => {
  const read = (f) => readFileSync(new URL("../" + f, import.meta.url), "utf8");
  assert.match(setToml(read("Cargo.toml"), "9.8.7"), /\[workspace\.package\]\r?\nversion = "9\.8\.7"/);
  const lock = setLock(read("Cargo.lock"), "9.8.7");
  assert.equal(lock.match(/version = "9\.8\.7"/g).length, 3);
  assert.equal(JSON.parse(read("app/src-tauri/tauri.conf.json")).version, undefined);
});

test("both kinds of Mac update from the same signed file", () => {
  const file = macUpdateFile("1.2.3", " sig\n", "ianlee74/yepbar", new Date(0));
  const mac = { signature: "sig", url: "https://github.com/ianlee74/yepbar/releases/download/v1.2.3/Yepbar-1.2.3-mac.app.tar.gz" };
  assert.deepEqual(file.platforms, { "darwin-aarch64": mac, "darwin-x86_64": mac });
});
