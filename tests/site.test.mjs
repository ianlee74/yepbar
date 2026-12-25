import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { macDownload, withMac } from "../scripts/site.mjs";

const page = readFileSync(new URL("../site/index.html", import.meta.url), "utf8");
const at = "https://github.com/ianlee74/yepbar/releases/";
const release = (v, names, more = {}) => ({ draft: false, prerelease: false, published_at: `2026-12-${v}T00:00:00Z`, html_url: at + "tag/" + v, assets: names.map((name) => ({ name, browser_download_url: `${at}download/${v}/${name}` })), ...more });

test("the Mac button waits for a published Mac file", () => {
  assert.equal(macDownload([]), "");
  assert.equal(macDownload([release(25, ["Yepbar-Setup-0.1.0.exe"]), release(26, ["a.dmg"], { draft: true }), release(27, ["a.dmg"], { prerelease: true })]), "");
  assert.equal(withMac(page, ""), page);
  assert.match(page, /Coming soon/);
});

test("then it links to the newest one, even after a Windows-only release", () => {
  const url = macDownload([release(28, ["a.exe"]), release(25, ["old.dmg"]), release(26, ["Yepbar.dmg", "a.exe"])]);
  assert.equal(url, at + "download/26/Yepbar.dmg");
  const html = withMac(page, url);
  assert.ok(html.includes(`<a class="button" href="${url}"><svg`) && !html.includes("Coming soon"));
  assert.equal(macDownload([release(26, ["arm.dmg", "intel.dmg"])]), at + "tag/26");
});

test("a changed page or odd address stops the publish", () => {
  assert.throws(() => withMac("<p>", at), /wasn't found/);
  assert.throws(() => withMac(page, 'https://github.com/"onclick'), /Unexpected/);
});
