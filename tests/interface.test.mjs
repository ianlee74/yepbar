// The interface shows text from other people, so what it may do is fixed here.
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

const read = (f) => JSON.parse(readFileSync(new URL("../app/src-tauri/" + f, import.meta.url), "utf8"));
const csp = Object.fromEntries(read("tauri.conf.json").app.security.csp.split(";").map((d) => d.trim().split(/ (.*)/s).slice(0, 2)));

test("the interface can load only its own files and call only the app", () => {
  assert.equal(csp["default-src"], "'none'");
  assert.equal(csp["connect-src"], "ipc: http://ipc.localhost");
  for (const kind of ["script-src", "style-src", "img-src"]) assert.equal(csp[kind], "'self'");
});

test("the panel can't change settings, settings can't act, and neither can read a secret", () => {
  const [panel, settings] = ["panel", "settings"].map((f) => read(`capabilities/${f}.json`));
  assert.deepEqual([panel.windows, settings.windows], [["panel"], ["settings"]]);
  for (const p of ["allow-save-settings", "allow-connect", "allow-settings-view"]) assert.ok(!panel.permissions.includes(p), p);
  for (const p of ["allow-confirm-action", "allow-open-action"]) assert.ok(!settings.permissions.includes(p), p);
  for (const p of [...panel.permissions, ...settings.permissions]) assert.match(p, /^(core:event:allow-(un)?listen|allow-[a-z-]+)$/);
  assert.ok(![...panel.permissions, ...settings.permissions].some((p) => /secret|token|password/.test(p)));
});
