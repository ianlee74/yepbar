import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import axe from "axe-core";
import { expect, test } from "vitest";
import { setBridge, type View } from "./bridge";
import { dialog, gate, mock, pr, run, view } from "./mock";
import { ago, clock, elapsed, Panel, when } from "./panel";

async function show(v: View = view()) {
  const m = mock(v);
  setBridge(m);
  render(<Panel />);
  await screen.findByText(/^Waiting on me/);
  return { m, user: userEvent.setup(), change: (next: View) => act(async () => m.show(next)) };
}
const row = (words: RegExp | string) => screen.getByText(words).closest<HTMLElement>(".row")!;
const sent = (m: ReturnType<typeof mock>, command: string) => m.calls.filter((c) => c[0] === command);

test("shows each item once, with what waits on me first", async () => {
  await show();
  const mine = screen.getByRole("region", { name: "Waiting on me (3)" });
  expect(within(mine).getAllByRole("listitem").filter((l) => l.dataset.key).map((l) => l.dataset.key)).toEqual(["ado/a1/pr/4809", "ado/a1/approval/1", "ado/a1/pr/4821"]);
  expect(document.querySelectorAll("[data-key]")).toHaveLength(9);
  expect(screen.getByRole("region", { name: "Pull requests (2)" })).toBeTruthy();
});

test("what waits on me runs from oldest to newest, PRs and pipelines together, and says when each was created", async () => {
  const at = (day: number) => new Date(2025, 2, day, 14, 5).getTime();
  await show(view({
    prs: [pr(9, { waiting: true, createdAt: at(9) }), pr(8, { waiting: true, createdAt: null }), pr(2, { waiting: true, createdAt: at(2) }), pr(1, { createdAt: at(1) })],
    runs: [gate(5, { createdAt: at(5) }), gate(1, { createdAt: at(1) })],
  }));
  const rows = within(screen.getByRole("region", { name: "Waiting on me (5)" })).getAllByRole("listitem");
  expect(rows.map((l) => l.dataset.key)).toEqual(["ado/a1/approval/1", "ado/a1/pr/2", "ado/a1/approval/5", "ado/a1/pr/9", "ado/a1/pr/8"]);
  expect(rows.map((l) => l.querySelector("time")?.textContent)).toEqual([1, 2, 5, 9].map((d) => when(at(d))).concat(undefined as never));
  expect(when(at(1))).toMatch(/2025/);
  expect(document.querySelectorAll("time")).toHaveLength(4);
});

test("text from the platform is never markup", async () => {
  await show();
  expect(screen.getByText(/<img src=x/)).toBeTruthy();
  expect(document.querySelector("img[src]")).toBeNull();
});

test("a row opens to its issues, and stays open after a refresh", async () => {
  const { m, user, change } = await show();
  await user.click(screen.getByRole("button", { name: /Upgrade the web framework/ }));
  const list = within(row(/Upgrade/)).getByRole("list", { name: "Issues" });
  await user.click(within(list).getByRole("link", { name: "Build failed: CI" }));
  expect(sent(m, "open_link")[0]![1]).toEqual({ url: "https://dev.azure.com/contoso/build/1" });
  await change(view());
  expect(within(row(/Upgrade/)).getByRole("list", { name: "Issues" })).toBeTruthy();
});

test("a focused button keeps focus when a refresh turns it off, and says why", async () => {
  const { m, change, user } = await show(view({ prs: [], runs: [gate(1)] }));
  const approve = screen.getByRole("button", { name: /^Approve shop-deploy/ });
  approve.focus();
  const off = "Can't confirm this approval is still pending";
  await change(view({ prs: [], runs: [gate(1, { stale: true, buttons: gate(1).buttons.map((b) => ({ ...b, off })) })] }));
  expect(document.activeElement).toBe(approve);
  expect(screen.getByText(off)).toBeTruthy();
  await user.click(approve);
  expect(sent(m, "open_action")).toHaveLength(0);
});

test("others' approvals name who they wait on and have no buttons", async () => {
  await show();
  const other = row("Waiting on approval: Staging (Verify)");
  expect(other.textContent).toContain("Waits on: Release approvers.");
  expect(within(other).queryByRole("button", { name: /Approve/ })).toBeNull();
  expect(within(other).getByRole("link", { name: "Open in Azure DevOps" })).toBeTruthy();
});

test("filters hide rows but not the count, and are remembered", async () => {
  const { user } = await show();
  await user.selectOptions(screen.getByRole("combobox", { name: "Filter by repository" }), "search");
  expect(screen.getByRole("heading", { name: "Waiting on me (3)" })).toBeTruthy();
  expect(screen.getByText("Hidden by your filters")).toBeTruthy();
  expect(document.querySelectorAll("[data-key]")).toHaveLength(1);
  expect(JSON.parse(localStorage.getItem("filters")!).repo).toBe("search");
  await user.click(screen.getByRole("button", { name: "Show 8 hidden" }));
  expect(document.querySelectorAll("[data-key]")).toHaveLength(9);
});

test("empty, loading, stale and signed-out words", async () => {
  const { change } = await show(view({ prs: [], runs: [], loaded: false, updatedAt: null }));
  expect(screen.getAllByText("Loading…")).toHaveLength(3);
  await change(view({ prs: [], runs: [], stale: true, notes: [{ account: "Contoso", text: "Run: az login", signIn: true }] }));
  for (const words of ["No active PRs", "No pipelines running or queued", "Run: az login", /· stale/]) expect(screen.getByText(words)).toBeTruthy();
});

test("several accounts are named on every row", async () => {
  const accounts = ["Contoso", "Fabrikam"].map((name, i) => ({ id: `a${i}`, name, signedOut: false, failing: false }));
  await show(view({ accounts, prs: [pr(1, { account: "Fabrikam" })], runs: [run(2)] }));
  expect(screen.getByText("Fabrikam / Payments")).toBeTruthy();
  expect(screen.getByText("Contoso / Payments")).toBeTruthy();
});

test("nothing is written without the dialog, and a double click confirms once", async () => {
  const { m, user } = await show();
  await user.click(screen.getByRole("button", { name: "Complete shop-api #4809" }));
  const box = await screen.findByRole("dialog");
  for (const words of ["Squash into one commit", "Deleted", "Not changed"]) expect(within(box).getByText(words)).toBeTruthy();
  expect(sent(m, "confirm_action")).toHaveLength(0);
  m.answers.confirm_action = () => new Promise(() => {});
  await user.dblClick(within(box).getByRole("button", { name: "Complete" }));
  expect(sent(m, "confirm_action")).toEqual([["confirm_action", { id: "one", comment: "" }]]);
});

test("Complete is filled only when there is no Approve beside it", async () => {
  const [approve, complete] = [pr(4821).buttons[0]!, view().snapshot.prs.find((p) => p.number === "4809")!.buttons[0]!];
  await show(view({ prs: [pr(1, { buttons: [complete] }), pr(2, { buttons: [approve, complete] })] }));
  const filled = (name: string) => screen.getByRole("button", { name }).classList.contains("filled");
  expect(filled("Complete shop-api #1")).toBe(true);
  expect(filled("Complete shop-api #2")).toBe(false);
  expect(filled("Approve shop-api #2")).toBe(false);
});

test("rejecting needs a reason", async () => {
  const { m, user } = await show();
  await user.click(screen.getByRole("button", { name: /^Reject shop-deploy/ }));
  const box = await screen.findByRole("dialog");
  expect(document.activeElement).toBe(within(box).getByLabelText("Reason"));
  await user.click(within(box).getByRole("button", { name: "Reject" }));
  expect(within(box).getByRole("alert").textContent).toBe("A reason is required to reject.");
  expect(sent(m, "confirm_action")).toHaveLength(0);
  await user.type(within(box).getByLabelText("Reason"), "Not today");
  await user.click(within(box).getByRole("button", { name: "Reject" }));
  expect(sent(m, "confirm_action")[0]![1]).toEqual({ id: "one", comment: "Not today" });
});

test("cancelling returns the keyboard to the button", async () => {
  const { m, user } = await show();
  const complete = screen.getByRole("button", { name: "Complete shop-api #4809" });
  await user.click(complete);
  const box = await screen.findByRole("dialog");
  await user.click(within(box).getByRole("button", { name: "Cancel" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(document.activeElement).toBe(complete);
  expect(sent(m, "confirm_action")).toHaveLength(0);
});

test("the dialog can't be confirmed while checking, after a refusal, and warns about a change", async () => {
  const { m, user, change } = await show(view({ dialog: dialog({ checking: true, id: "", plan: null }) }));
  await user.click(await screen.findByRole("button", { name: "Complete" }));
  await change(view({ dialog: dialog({ id: "", plan: null, error: "That PR is a draft." }) }));
  expect(screen.getByRole("alert").textContent).toBe("That PR is a draft.");
  expect(within(screen.getByRole("dialog")).queryByRole("button", { name: "Complete" })).toBeNull();
  expect(sent(m, "confirm_action")).toHaveLength(0);
  await change(view({ dialog: dialog({ changed: true }) }));
  expect(screen.getByRole("alert").textContent).toMatch(/nothing was sent/);
});

test("a notification brings up its row, even one a filter hides", async () => {
  localStorage.setItem("filters", JSON.stringify({ repo: "search" }));
  await show(view({}, { focus: { key: "ado/a1/approval/1", n: 1 } }));
  await waitFor(() => expect(row("Waiting on approval: Production (Deploy)").contains(document.activeElement)).toBe(true));
});

test("Esc closes the panel", async () => {
  const { m, user } = await show();
  await user.keyboard("{Escape}");
  expect(sent(m, "close_panel")).toHaveLength(1);
});

test("an update counts down in the title bar, and a click installs it once", async () => {
  const update = { version: "9.9.9", at: Date.now() + 272_000, installing: false };
  const { m, user, change } = await show(view({}, { update }));
  const button = within(screen.getByRole("banner")).getByRole("button", { name: /^Update 4:3[12]$/ });
  expect(button.title).toContain("Yepbar 9.9.9");
  await user.click(button);
  expect(sent(m, "install_update")).toHaveLength(1);
  await change(view({}, { update: { ...update, installing: true } }));
  await user.click(screen.getByRole("button", { name: "Updating…" }));
  expect(sent(m, "install_update")).toHaveLength(1);
});

test("an update that waits to be asked has no countdown, and a failure says why", async () => {
  const { m, user } = await show(view({}, { update: { version: "9.9.9", at: null, installing: false } }));
  m.answers.install_update = () => Promise.reject("The update didn't install. Nothing was changed.");
  await user.click(screen.getByRole("button", { name: "Update" }));
  expect((await screen.findByRole("alert")).textContent).toContain("didn't install");
});

test("as a window, the header is the title bar", async () => {
  const { m, user, change } = await show(view({}, { window: true }));
  expect(screen.getByRole("banner").className).toBe("title-bar");
  await user.click(screen.getByRole("button", { name: "Minimize" }));
  await user.click(screen.getByRole("button", { name: "Close" }));
  expect(sent(m, "close_panel")).toHaveLength(2);
  await change(view());
  expect(screen.queryByRole("button", { name: "Minimize" })).toBeNull();
  expect(screen.getByRole("banner").className).toBe("");
});

test("times read as asked", () => {
  expect([elapsed(12 * 60000), elapsed(65 * 60000), elapsed(-5)]).toEqual(["12m", "1h 05m", "0m"]);
  expect([clock(300_000), clock(61_000), clock(8_200), clock(-5)]).toEqual(["5:00", "1:01", "0:09", "0:00"]);
  expect([ago(4000), ago(600000)]).toEqual(["4 s", "10 min"]);
});

test("has no accessibility faults a tool can find", async () => {
  await show(view({ dialog: null, notes: [{ account: "Contoso", text: "x", signIn: false }] }, { window: true, update: { version: "9.9.9", at: Date.now() + 60_000, installing: false } }));
  const found = await axe.run(document.body, { rules: { "color-contrast": { enabled: false }, region: { enabled: false } } });
  expect(found.violations.map((v) => `${v.id}: ${v.nodes[0]?.html}`)).toEqual([]);
});
