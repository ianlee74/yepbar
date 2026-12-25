// Runs "Yepbar Test" on a Mac against the imitation of Azure DevOps, like test-installed.ps1 does on Windows.
// It has its own name and settings, contacts only 127.0.0.1, and leaves screenshots in mac-test/.
//
// Build first:
//   pnpm --dir ui build
//   pnpm --dir app tauri build --debug --bundles app --features test-server --config src-tauri/tauri.test.conf.json
//   cargo build -p yepbar-azure-devops --example fake-server
//
// Pressing a real notification's button is a manual check.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join, resolve } from "node:path";

const id = "io.github.ianlee74.yepbar.test";
const target = process.env.CARGO_TARGET_DIR ?? "target";
const bundle = resolve(target, "debug/bundle/macos/Yepbar Test.app");
const exe = join(bundle, "Contents/MacOS/yepbar");
const data = join(homedir(), "Library/Application Support", id);
const log = join(homedir(), "Library/Logs", id, "yepbar.log");
const writes = join(tmpdir(), "yepbar-test-writes.txt");
const agents = join(homedir(), "Library/LaunchAgents");
const gate = "azure-devops/a1/approval/11111111-1111-4111-8111-111111111111";
const wait = (ms) => new Promise((r) => setTimeout(r, ms));
let failed = 0, mark = 0;

const that = (name, ok) => { console.log(`${ok ? "PASS" : "FAIL"}  ${name}`); if (!ok) failed++; };
const all = () => (existsSync(log) ? readFileSync(log, "utf8") : "");
const since = () => all().slice(mark);
const setMark = () => { mark = all().length; };
const seen = async (pattern, seconds = 15) => {
  for (const until = Date.now() + seconds * 1000; Date.now() < until; await wait(200)) if (pattern.test(since())) return true;
  return false;
};
const send = (...args) => execFileSync(exe, ["--test", ...args], { timeout: 20_000 });
const state = async () => { setMark(); send("state"); await seen(/test state/); return since(); };
const sent = async () => { await wait(600); return existsSync(writes) ? readFileSync(writes, "utf8").split("\n").filter(Boolean) : []; };
const shot = (name) => { try { execFileSync("screencapture", ["-x", `mac-test/${name}.png`]); } catch { console.log("      no screenshot of " + name); } };

mkdirSync("mac-test", { recursive: true });
rmSync(data, { recursive: true, force: true });
rmSync(log, { force: true });
rmSync(join(tmpdir(), "yepbar-test-stop.txt"), { force: true });
mkdirSync(data, { recursive: true });
const settings = (dock) => writeFileSync(join(data, "settings.json"), JSON.stringify({
  schemaVersion: 1,
  accounts: [{ id: "a1", provider: "azure-devops", name: "Contoso", organization: "contoso", signIn: "azure-cli" }],
  sources: [{ id: "s1", account: "a1", project: "My Project" }],
  app: { pollSeconds: 15, checkForUpdates: false, taskbarButton: dock },
}));
settings(false);
const server = spawn(join(target, "debug/examples/fake-server"), { stdio: ["ignore", "pipe", "inherit"] });
await new Promise((r) => server.stdout.once("data", r));
// The way macOS starts apps. Started as a plain program, it counts as part of the terminal.
const start = () => execFileSync("open", ["-n", "--stderr", resolve("mac-test/stderr.txt"), bundle, "--args", "--at-sign-in"]);
const running = () => { try { execFileSync("pgrep", ["-f", exe]); return true; } catch { return false; } };
start();

try {
  that("listens for notification clicks", await seen(/notifications registered=Ok\(\(\)\) listening=Ok\(\(\)\)/, 30));
  that("the count is one PR and two approvals", await seen(/tray face=3 warn=false .*ok=true/));
  that("the first look gives one summary", await seen(/notify summary/));
  that("starting at login opens nothing", !/panel open/.test(since()));
  await wait(1500); shot("1-menu-bar");

  setMark(); send("notify");
  that("macOS answers about a notification", await seen(/test notify/));
  console.log("      " + (/test notify .*/.exec(since())?.[0] ?? "no answer"));
  await wait(1000); shot("1b-notification");

  setMark(); send("open");
  that("the panel opens", await seen(/panel open reused=false/));
  that("an open panel reads details", await seen(/\/policy\/evaluations 200/));
  await wait(1500); shot("2-panel");

  setMark(); send("click", `approve|${gate}`);
  that("a click finds its item", await seen(/click: approve found=true/));
  await wait(1000);
  that("it opens the question, checked", /ApproveGate checking=false error=None/.test(await state()));
  that("and sends nothing", (await sent()).length === 0);
  shot("3-question");
  setMark(); send("confirm");
  that("confirming sends the approval", await seen(/action ApproveGate .*-> done/));
  that("the count goes down", await seen(/tray face=2 /));
  const w = await sent();
  that("one write, to the right place", w.length === 1 && /^PATCH .*\/pipelines\/approvals .*11111111.*"approved"/.test(w[0]));

  setMark(); send("click", "approve|azure-devops/a1/approval/not-real");
  that("a click on an unknown item is refused", await seen(/found=false/));
  send("hide");
  setMark(); send("settings"); await wait(2500); shot("4-settings");

  setMark(); send("autostart");
  that("starting at login can be turned on", await seen(/test autostart true on=Some\(true\)/));
  const mine = readdirSync(agents).filter((f) => readFileSync(join(agents, f), "utf8").includes("Yepbar Test.app"));
  that("macOS will start it quietly", mine.length === 1 && readFileSync(join(agents, mine[0]), "utf8").includes("--at-sign-in"));
  mine.forEach((f) => rmSync(join(agents, f)));

  send("quit");
  for (let i = 0; i < 25 && running(); i++) await wait(200);
  that("quits", !running());

  settings(true);
  setMark(); start();
  that("starts again with a Dock icon", await seen(/tray face=2 .*ok=true/, 30));
  send("open"); await seen(/panel open/); await wait(1500); shot("5-dock");
  that("nothing is notified twice after a restart", !/notify (items|summary)/.test(since()));
  that("the log holds no token or title", !/test-only|Basic |Title 1/.test(all()));
} catch (e) {
  that(`runs to the end: ${e.message}`, false);
} finally {
  if (running()) execFileSync("pkill", ["-f", exe]);
  if (existsSync("mac-test/stderr.txt")) console.log("----- stderr\n" + readFileSync("mac-test/stderr.txt", "utf8"));
  server.kill();
}
if (failed) console.log("----- log\n" + all());
console.log(`----- ${failed} failed`);
process.exit(failed ? 1 : 0);
