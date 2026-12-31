// The only way out of the interface. It shows what Rust sends, and asks Rust to act.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type Tone = "red" | "amber" | "blue" | "grey";
export type State = "next" | "stopped" | "in-progress" | "done" | "not-started";
export type Action = "approvePr" | "completePr" | "approveGate" | "rejectGate";
export type Issue = { text: string; tone: Tone; url: string | null };
export type RowButton = { action: Action; label: string; off: string | null; busy: boolean };
export type PrRow = {
  key: string; account: string; source: string; project: string; repo: string; number: string; title: string; url: string;
  author: string; createdAt: number | null; target: string; draft: boolean; autoComplete: boolean; workItem: string | null; workItemUrl: string | null;
  myReview: "none" | "approved" | "approvedWithSuggestions" | "waitingForAuthor" | "rejected" | "declined";
  issues: Issue[]; state: State; waiting: boolean; stale: boolean; buttons: RowButton[]; message: string | null;
};
export type RunRow = {
  key: string; account: string; source: string; project: string; pipeline: string; number: string; url: string; platform: string;
  label: string; repo: string | null; branch: string; requestedBy: string; createdAt: number | null; since: number | null; state: State; gate: boolean;
  waiting: boolean; waitsOn: string[]; stale: boolean; buttons: RowButton[]; message: string | null;
};
export type Plan = { mergeStrategy: string | null; deletesSource: boolean; completesWorkItems: boolean; commit: string | null };
export type Dialog = {
  id: string; key: string; action: Action; question: string; subtitle: string; instructions: string;
  comment: "none" | "optional" | "required"; plan: Plan | null; target: string; checking: boolean; changed: boolean; error: string | null;
};
export type Snapshot = {
  updatedAt: number | null; loaded: boolean; stale: boolean; refreshing: boolean;
  notes: { account: string; text: string; signIn: boolean }[]; waitingPrs: number; waitingApprovals: number;
  prs: PrRow[]; runs: RunRow[]; accounts: { id: string; name: string; signedOut: boolean; failing: boolean }[];
  dialog: Dialog | null; pausedUntil: number | null;
};
/** `at` is when it installs by itself. Without it, only a click installs it. */
export type Update = { version: string; at: number | null; installing: boolean };
export type Theme = "system" | "light" | "dark";
export type View = {
  snapshot: Snapshot; theme: Theme; pinned: boolean; window: boolean; focus: { key: string; n: number } | null; notice: string | null; update: Update | null;
};

export type RequiredComment = { enabled: boolean; branchPattern: string; marker: string; passPattern: string; missingText: string; notPassText: string };
export type Rules = {
  scope: "reviewer" | "all"; includeMine: boolean | null; notifyPr: boolean; notifyApproval: boolean; notifyReady: boolean; notifyStageFailed: boolean;
  mergeStrategy: string; deleteSourceBranch: boolean; completeWorkItems: boolean; promotionPairs: [string, string][];
  protectedBranches: string[]; ticketPattern: string; requiredComment: RequiredComment;
};
export type Overrides = Partial<Omit<Rules, "requiredComment">> & { requiredComment?: Partial<RequiredComment> };
export type Account = {
  id: string; provider: string; name: string; organization: string; signIn: "azure-cli" | "pat"; tenant: string | null; readOnly: boolean;
};
export type Source = { id: string; account: string; project: string; repositories: string[]; rules: Overrides };
export type AppSettings = {
  pollSeconds: number; startAtSignIn: boolean; taskbarButton: boolean; theme: Theme; notifySignIn: boolean; reminderMinutes: number; checkForUpdates: boolean;
};
export type Settings = { schemaVersion: number; accounts: Account[]; sources: Source[]; rules: Rules; app: AppSettings };
export type SettingsView = {
  settings: Settings; defaults: Rules; locked: string | null; note: string | null; elevated: boolean; version: string; update: string | null;
  tokens: Record<string, boolean>;
};
export type Project = { name: string; repositories: string[] };
export type Connected = { me: { id: string; name: string }; projects: Project[] };

export type Bridge = {
  call: <T>(command: string, args?: Record<string, unknown>) => Promise<T>;
  onChange: (told: () => void) => () => void;
};

const tauri: Bridge = {
  call: invoke,
  onChange: (told) => {
    const stop = listen("changed", told);
    return () => void stop.then((s) => s());
  },
};

/** Only wording and a few hints differ on a Mac. */
export const mac = /Macintosh/.test(globalThis.navigator?.userAgent ?? "");
export const system = mac ? "macOS" : "Windows";
export const signInLabel = mac ? "Start when I log in" : "Start when I sign in to Windows";
export const taskbarLabel = mac ? "Also show Yepbar in the Dock" : "Also show a button on the taskbar";

let bridge: Bridge = tauri;
export const setBridge = (b: Bridge) => void (bridge = b);
export const call: Bridge["call"] = (command, args) => bridge.call(command, args);
export const onChange: Bridge["onChange"] = (told) => bridge.onChange(told);
/** Calls that answer with an error text show it to the person. */
export const text = (e: unknown) => (typeof e === "string" ? e : "Something went wrong.");
