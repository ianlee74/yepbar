// Made-up data for working on the interface in a browser, and for its tests.
import type { Bridge, Dialog, PrRow, RowButton, RunRow, SettingsView, View } from "./bridge";

const HOUR = 3600_000;
const button = (action: RowButton["action"], label: string, more: Partial<RowButton> = {}): RowButton => ({ action, label, off: null, busy: false, ...more });
export const pr = (n: number, more: Partial<PrRow> = {}): PrRow => ({
  key: `ado/a1/pr/${n}`, account: "Contoso", source: "s1", project: "Payments", repo: "shop-api", number: String(n), title: `Change number ${n}`,
  url: `https://dev.azure.com/contoso/pr/${n}`, author: "Pat Other", createdAt: Date.now() - 3 * HOUR, target: "dev", draft: false, myReview: "none", autoComplete: false, workItem: null, workItemUrl: null,
  issues: [], state: "not-started", waiting: false, stale: false, buttons: [button("approvePr", "Approve")], message: null, ...more,
});
export const run = (n: number, more: Partial<RunRow> = {}): RunRow => ({
  key: `ado/a1/run/${n}`, account: "Contoso", source: "s1", project: "Payments", pipeline: "shop-deploy", number: `2026.${n}`, url: `https://dev.azure.com/contoso/run/${n}`,
  platform: "Azure DevOps", label: "Running", repo: "shop-api", branch: "dev", requestedBy: "Sam Lee", createdAt: Date.now() - 26 * HOUR, since: Date.now() - 65 * 60000, state: "in-progress", gate: false,
  waiting: false, waitsOn: [], stale: false, buttons: [], message: null, ...more,
});
export const gate = (n: number, more: Partial<RunRow> = {}) =>
  run(n, { key: `ado/a1/approval/${n}`, gate: true, waiting: true, state: "next", label: "Waiting on approval: Production (Deploy)", buttons: [button("approveGate", "Approve"), button("rejectGate", "Reject")], ...more });

export const view = (more: Partial<View["snapshot"]> = {}, top: Partial<View> = {}): View => {
  const prs = more.prs ?? [
    pr(4821, { title: "Retry card payments when the bank times out", state: "next", waiting: true, workItem: "1203", workItemUrl: "https://dev.azure.com/contoso/wi/1203", issues: [{ text: "2 unresolved threads", tone: "amber", url: null }] }),
    pr(4817, { title: "<img src=x onerror=alert(1)> Upgrade the web framework", state: "stopped", repo: "shop-web", issues: [{ text: "Build failed: CI", tone: "red", url: "https://dev.azure.com/contoso/build/1" }], myReview: "rejected" }),
    pr(4809, { title: "Show delivery dates in the basket", state: "done", waiting: true, createdAt: Date.now() - 75 * HOUR, buttons: [button("completePr", "Complete")], myReview: "approved", autoComplete: true }),
    pr(4799, { title: "Try the new search", draft: true, project: "Platform", repo: "search" }),
  ];
  const runs = more.runs ?? [gate(1), gate(2, { waiting: false, waitsOn: ["Release approvers"], buttons: [], label: "Waiting on approval: Staging (Verify)" }), run(3), run(4, { state: "stopped", label: "Stage failed: Test" }), run(5, { state: "not-started", label: "Queued" })];
  return {
    snapshot: {
      updatedAt: Date.now() - 4000, loaded: true, stale: false, refreshing: false, notes: [], waitingPrs: prs.filter((p) => p.waiting).length, waitingApprovals: runs.filter((r) => r.waiting).length,
      accounts: [{ id: "a1", name: "Contoso", signedOut: false, failing: false }], dialog: null, pausedUntil: null, ...more, prs, runs,
    },
    theme: "system", pinned: false, window: false, focus: null, notice: null, update: null, ...top,
  };
};
export const dialog = (more: Partial<Dialog> = {}): Dialog => ({
  id: "one", key: "ado/a1/pr/4809", action: "completePr", question: "Complete shop-api #4809 into dev now?", subtitle: "Show delivery dates in the basket", instructions: "", comment: "none",
  plan: { mergeStrategy: "squash", deletesSource: true, completesWorkItems: false, commit: "c" }, target: "feature/dates", checking: false, changed: false, error: null, ...more,
});
export const settings = (empty = false): SettingsView => {
  const rules: SettingsView["defaults"] = {
    scope: "reviewer", includeMine: null, notifyPr: true, notifyApproval: true, notifyReady: false, notifyStageFailed: false, mergeStrategy: "squash", deleteSourceBranch: false, completeWorkItems: false,
    promotionPairs: [], protectedBranches: ["dev", "main", "release/*"], ticketPattern: "(\\d+)", requiredComment: { enabled: false, branchPattern: "", marker: "", passPattern: "", missingText: "Required comment missing", notPassText: "Required comment is not a pass" },
  };
  return {
    settings: {
      schemaVersion: 1, rules, app: { pollSeconds: 30, startAtSignIn: false, taskbarButton: false, theme: "system", notifySignIn: true, reminderMinutes: 0, checkForUpdates: true },
      accounts: empty ? [] : [{ id: "a1", provider: "azure-devops", name: "Contoso", organization: "contoso", signIn: "pat", tenant: null, readOnly: false }],
      sources: empty ? [] : [{ id: "s1", account: "a1", project: "Payments", repositories: [], rules: { scope: "all" } }],
    },
    defaults: rules, locked: null, note: null, elevated: false, version: "0.0.0", update: null, tokens: { a1: true },
  };
};

export type Mock = Bridge & { calls: [string, Record<string, unknown> | undefined][]; show: (v: View) => void; answers: Record<string, (a: any) => unknown> };
/** The panel as a window, with an update counting down. */
const updating = () => view({}, { window: true, update: { version: "9.9.9", at: Date.now() + 5 * 60_000, installing: false } });
export function mock(first: View = globalThis.location?.search === "?update" ? updating() : view(), emptySettings = globalThis.location?.search === "?first"): Mock {
  let now = first;
  let saved = settings(emptySettings);
  const told = new Set<() => void>();
  const m: Mock = {
    calls: [],
    answers: {
      view: () => now,
      settings_view: () => saved,
      save_settings: ({ settings }) => void (saved = { ...saved, settings }),
      read_address: () => ({ organization: "contoso", project: "Payments" }),
      organizations: () => (globalThis.location?.search === "?first" ? ["contoso", "fabrikam"] : Promise.reject("The Azure CLI isn't signed in. Run: az login")),
      connect: () => ({ me: { id: "me", name: "Test Person" }, projects: [{ name: "Payments", repositories: ["shop-api", "shop-web"] }, { name: "Platform", repositories: ["search"] }] }),
      preview: () => ({ reviewer: 2, all: 7 }),
      open_action: ({ key, action }) => m.show({ ...now, snapshot: { ...now.snapshot, dialog: dialog(action === "completePr" ? { key } : { key, action, plan: null, comment: action === "rejectGate" ? "required" : action === "approveGate" ? "optional" : "none", question: `Go ahead with ${key}?`, instructions: action.endsWith("Gate") ? "Check the change ticket first." : "" }) } }),
      cancel_action: () => m.show({ ...now, snapshot: { ...now.snapshot, dialog: null } }),
      confirm_action: () => m.show({ ...now, snapshot: { ...now.snapshot, dialog: null } }),
      set_pinned: ({ pinned }) => m.show({ ...now, pinned }),
    },
    show: (v) => { now = v; told.forEach((t) => t()); },
    call: async (command, args) => { m.calls.push([command, args]); return m.answers[command]?.(args ?? {}) as never; },
    onChange: (t) => { told.add(t); return () => told.delete(t); },
  };
  return m;
}
