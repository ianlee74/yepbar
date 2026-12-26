import { useCallback, useEffect, useId, useState, type ReactNode } from "react";
import { call, onChange, text, type Account, type Overrides, type RequiredComment, type Rules, type Settings, type SettingsView, type Source, mac, signInLabel, system, taskbarLabel } from "./bridge";
import { AddAccount, FirstRun, ProjectPicker, SignInFields } from "./setup";
import { useTheme } from "./panel";

const PAGES = ["Accounts", "Sources", "Rules", "Notifications", "General", "About"] as const;
type Page = (typeof PAGES)[number];

export function Check({ label, hint, value, set, off }: { label: string; hint?: string; value: boolean; set: (v: boolean) => void; off?: boolean }) {
  const id = useId();
  return (
    <div className="field check">
      <input id={id} type="checkbox" checked={value} disabled={off} aria-describedby={hint && id + "h"} onChange={(e) => set(e.target.checked)} />
      <label htmlFor={id}>{label}</label>
      {hint && <small id={id + "h"}>{hint}</small>}
    </div>
  );
}
export function Text({ label, hint, value, set, ...rest }: { label: string; hint?: string; value: string; set: (v: string) => void; type?: string; placeholder?: string; lines?: number; autoFocus?: boolean }) {
  const id = useId();
  const { lines, ...input } = rest;
  const shared = { id, value, spellCheck: false, autoComplete: "off", "aria-describedby": hint && id + "h" };
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {lines ? <textarea {...shared} rows={lines} onChange={(e) => set(e.target.value)} /> : <input {...shared} {...input} onChange={(e) => set(e.target.value)} />}
      {hint && <small id={id + "h"}>{hint}</small>}
    </div>
  );
}
export function Choice<T extends string>({ label, value, options, set }: { label: string; value: T; options: [T, ReactNode][]; set: (v: T) => void }) {
  const name = useId();
  return (
    <fieldset>
      <legend>{label}</legend>
      {options.map(([v, words]) => (
        <label key={v} className="radio"><input type="radio" name={name} checked={value === v} onChange={() => set(v)} /> <span>{words}</span></label>
      ))}
    </fieldset>
  );
}

const lines = (v: string[]) => v.join("\n");
/** Blank lines go only when the settings are saved, so typing a new line works. */
const unlines = (v: string) => v.split("\n").map((l) => l.trim());
const pairs = (v: [string, string][]) => v.map(([a, b]) => (b || a.endsWith(" ") ? `${a} -> ${b}` : a)).join("\n");
const unpairs = (v: string) => v.split("\n").map((l): [string, string] => {
  const [a = "", b = ""] = l.split(/\s*(?:->|→)\s*/);
  return [a, b];
});

function tidy(r: Overrides): Overrides {
  return {
    ...r,
    ...(r.protectedBranches && { protectedBranches: r.protectedBranches.filter(Boolean) }),
    ...(r.promotionPairs && { promotionPairs: r.promotionPairs.map(([a, b]): [string, string] => [a.trim(), b.trim()]).filter(([a, b]) => a && b) }),
  };
}

/** The same fields for the global rules and for one source. For a source, only what it changes is stored. */
export function RuleFields({ base, own, set, part }: { base: Rules; own?: Overrides; set: (r: Overrides) => void; part: "rules" | "notifications" }) {
  const now = { ...base, ...own, requiredComment: { ...base.requiredComment, ...own?.requiredComment } } as Rules;
  const change = (c: Overrides) => set(own ? { ...own, ...c } : { ...base, ...c } as Overrides);
  const comment = (c: Partial<RequiredComment>) => change({ requiredComment: { ...(own ? own.requiredComment : base.requiredComment), ...c } });
  const wrap = (names: (keyof Rules)[], field: ReactNode) => {
    const changed = own && names.some((n) => n in own);
    const clear = () => set(Object.fromEntries(Object.entries(own!).filter(([k]) => !names.includes(k as keyof Rules))));
    return (
      <div className={changed ? "rule changed" : "rule"}>
        {field}
        {changed && <p className="small">Only for this source. <button type="button" className="link" onClick={clear}>Use the general rule</button></p>}
      </div>
    );
  };
  const c = now.requiredComment;
  if (part === "notifications") {
    return (
      <>
        {wrap(["notifyPr"], <Check label="A PR starts waiting on me" value={now.notifyPr} set={(notifyPr) => change({ notifyPr })} />)}
        {wrap(["notifyApproval"], <Check label="An approval I can act on starts waiting" value={now.notifyApproval} set={(notifyApproval) => change({ notifyApproval })} />)}
        {wrap(["notifyReady"], <Check label="A PR I created is ready to complete" hint="Reads the checks of your PRs in the background." value={now.notifyReady} set={(notifyReady) => change({ notifyReady })} />)}
        {wrap(["notifyStageFailed"], <Check label="A stage failed in a run I queued" hint="Reads your runs' stages in the background." value={now.notifyStageFailed} set={(notifyStageFailed) => change({ notifyStageFailed })} />)}
      </>
    );
  }
  return (
    <>
      {wrap(["scope"], <Choice label="Which PRs wait on me" value={now.scope} set={(scope) => change({ scope })} options={[["reviewer", "Those where I, or a group I'm in, am a reviewer"], ["all", "Every active PR"]]} />)}
      {wrap(["includeMine"], <Check label="Include PRs I created" value={now.includeMine ?? now.scope === "all"} set={(includeMine) => change({ includeMine })} />)}
      <h3>Completing a PR</h3>
      {wrap(["mergeStrategy"], (
        <Choice label="Merge strategy, when neither the PR nor its repository names one" value={now.mergeStrategy} set={(mergeStrategy) => change({ mergeStrategy })}
          options={[["squash", "Squash into one commit"], ["noFastForward", "Merge commit"], ["rebase", "Rebase and fast-forward"], ["rebaseMerge", "Rebase, then merge commit"]]} />
      ))}
      {wrap(["deleteSourceBranch"], <Check label="Delete the source branch when the PR doesn't say" value={now.deleteSourceBranch} set={(deleteSourceBranch) => change({ deleteSourceBranch })} />)}
      {wrap(["completeWorkItems"], <Check label="Complete linked work items when the PR doesn't say" value={now.completeWorkItems} set={(completeWorkItems) => change({ completeWorkItems })} />)}
      {wrap(["promotionPairs"], <Text label="Promotions" hint="One per line, such as dev -> test. These always use a merge commit and keep the source branch." lines={3} value={pairs(now.promotionPairs)} set={(v) => change({ promotionPairs: unpairs(v) })} />)}
      {wrap(["protectedBranches"], <Text label="Branches never to delete" hint="One per line. End with * to match a prefix." lines={5} value={lines(now.protectedBranches)} set={(v) => change({ protectedBranches: unlines(v) })} />)}
      <h3>Reading PRs</h3>
      {wrap(["ticketPattern"], <Text label="Ticket pattern" hint="A regular expression, tried on the title and then the branch. The first group is the number." value={now.ticketPattern} set={(ticketPattern) => change({ ticketPattern })} />)}
      {wrap(["requiredComment"], (
        <>
          <Check label="Require a comment on some PRs" hint="For teams whose bot posts a test result as a comment." value={c.enabled} set={(enabled) => comment({ enabled })} />
          {c.enabled && (
            <div className="nested">
              <Text label="Source branches it applies to (pattern)" value={c.branchPattern} set={(branchPattern) => comment({ branchPattern })} />
              <Text label="The comment ends with" value={c.marker} set={(marker) => comment({ marker })} />
              <Text label="It is a pass when it matches (pattern)" value={c.passPattern} set={(passPattern) => comment({ passPattern })} />
              <Text label="Text when it is missing" value={c.missingText} set={(missingText) => comment({ missingText })} />
              <Text label="Text when it isn't a pass" value={c.notPassText} set={(notPassText) => comment({ notPassText })} />
            </div>
          )}
        </>
      ))}
    </>
  );
}

export function SettingsWindow() {
  const [view, setView] = useState<SettingsView>();
  const [draft, setDraft] = useState<Settings>();
  const [page, setPage] = useState<Page>("Accounts");
  const [message, setMessage] = useState<{ bad: boolean; text: string }>();
  const [adding, setAdding] = useState(false);
  const [firstRun, setFirstRun] = useState<boolean>();

  const load = useCallback(async (replace: boolean) => {
    const v = await call<SettingsView>("settings_view");
    setView(v);
    setDraft((d) => (replace || !d ? v.settings : d));
    setFirstRun((f) => f ?? v.settings.sources.length === 0);
  }, []);
  useEffect(() => {
    void load(true);
    return onChange(() => void load(false));
  }, [load]);
  useTheme(draft?.app.theme);
  if (!view || !draft) return <main className="settings" aria-busy="true" />;

  const dirty = JSON.stringify(draft) !== JSON.stringify(view.settings);
  const save = async (next: Settings = draft): Promise<boolean> => {
    const clean: Settings = { ...next, rules: tidy(next.rules) as Rules, sources: next.sources.map((s) => ({ ...s, rules: tidy(s.rules) })) };
    try {
      await call("save_settings", { settings: clean });
      await load(true);
      setMessage({ bad: false, text: "Saved." });
      return true;
    } catch (e) {
      setMessage({ bad: true, text: text(e) });
      return false;
    }
  };
  const app = (c: Partial<Settings["app"]>) => setDraft({ ...draft, app: { ...draft.app, ...c } });

  if (firstRun) return <FirstRun view={view} save={save} error={message?.bad ? message.text : undefined} done={() => { setFirstRun(false); setMessage(undefined); }} />;

  return (
    <main className="settings">
      <nav aria-label="Settings pages">
        <h1>Settings</h1>
        {PAGES.map((p) => <button key={p} type="button" aria-current={p === page ? "page" : undefined} onClick={() => { setPage(p); setAdding(false); }}>{p}</button>)}
      </nav>
      <div className="page">
        {[view.locked, view.note, view.elevated && "Yepbar is running as administrator. Windows may not show its notifications. Quit it and start it normally."].map((n) => n && <p key={n} className="note" role="status">{n}</p>)}
        <h2>{page}</h2>
        {page === "Accounts" && !adding && (
          <>
            {draft.accounts.map((a) => <AccountCard key={a.id} account={a} hasToken={!!view.tokens[a.id]} setDraft={setDraft} />)}
            <button type="button" onClick={() => setAdding(true)}>Add an account</button>
          </>
        )}
        {page === "Accounts" && adding && (
          <AddAccount cancel={() => setAdding(false)} done={async (account, sources) => {
            if (await save({ ...draft, accounts: [...draft.accounts, account], sources: [...draft.sources, ...sources] })) setAdding(false);
          }} />
        )}
        {page === "Sources" && <Sources draft={draft} setDraft={setDraft} />}
        {page === "Rules" && (
          <>
            <p>These apply everywhere, unless a source changes them.</p>
            <RuleFields part="rules" base={draft.rules} set={(rules) => setDraft({ ...draft, rules: rules as Rules })} />
            <button type="button" onClick={() => setDraft({ ...draft, rules: view.defaults })}>Restore defaults</button>
          </>
        )}
        {page === "Notifications" && (
          <>
            <RuleFields part="notifications" base={draft.rules} set={(rules) => setDraft({ ...draft, rules: rules as Rules })} />
            <Check label="A sign-in stops working" value={draft.app.notifySignIn} set={(notifySignIn) => app({ notifySignIn })} />
            <Text label="Remind me every (minutes) while something waits" type="number" hint="0 is off." value={String(draft.app.reminderMinutes)} set={(v) => app({ reminderMinutes: Math.max(0, Math.trunc(Number(v) || 0)) })} />
            <TestNotification />
          </>
        )}
        {page === "General" && (
          <>
            <Check label={signInLabel} value={draft.app.startAtSignIn} set={(startAtSignIn) => app({ startAtSignIn })} />
            <Check label={taskbarLabel} hint={`The panel becomes an ordinary window, and its ${mac ? "icon" : "button"} shows the count.`} value={draft.app.taskbarButton} set={(taskbarButton) => app({ taskbarButton })} />
            <Choice label="Theme" value={draft.app.theme} set={(theme) => app({ theme })} options={[["system", `Same as ${system}`], ["light", "Light"], ["dark", "Dark"]]} />
            <Text label="Check every (seconds)" type="number" hint="At least 15." value={String(draft.app.pollSeconds)} set={(v) => app({ pollSeconds: Math.max(0, Math.trunc(Number(v) || 0)) })} />
          </>
        )}
        {page === "About" && <About view={view} set={(checkForUpdates) => app({ checkForUpdates })} on={draft.app.checkForUpdates} />}
      </div>
      {(dirty || message) && (
        <footer>
          <p role={message?.bad ? "alert" : "status"} className={message?.bad ? "bad" : ""}>{message?.bad || !dirty ? message?.text : "You have unsaved changes."}</p>
          {dirty && <button type="button" onClick={() => { setDraft(view.settings); setMessage(undefined); }}>Discard</button>}
          {dirty && <button type="button" className="primary" aria-disabled={!!view.locked} onClick={() => !view.locked && void save()}>Save</button>}
        </footer>
      )}
    </main>
  );
}

function TestNotification() {
  const [said, say] = useState("");
  return (
    <div className="field">
      <button type="button" onClick={() => void call("test_notification").then(() => say(`Sent. If you don't see it, check Do Not Disturb and the notification settings in ${mac ? "System Settings" : "Windows"}.`), (e) => say(text(e)))}>Send a test notification</button>
      <small role="status">{said}</small>
    </div>
  );
}

function AccountCard({ account: a, hasToken, setDraft }: { account: Account; hasToken: boolean; setDraft: (f: (d: Settings | undefined) => Settings | undefined) => void }) {
  const [token, setToken] = useState("");
  const [said, say] = useState<string>();
  const [removing, setRemoving] = useState(false);
  const change = (c: Partial<Account>) => setDraft((d) => d && { ...d, accounts: d.accounts.map((x) => (x.id === a.id ? { ...x, ...c } : x)) });
  const test = () => {
    say("Checking…");
    void call<{ me: { name: string } }>("connect", { account: a, token: token || null }).then(
      (r) => { say(`Signed in as ${r.me.name}.${token ? " Save to keep the new token." : ""}`); if (token) { setToken(""); change({ signIn: "pat", tokenSetAt: Date.now() } as Partial<Account>); } },
      (e) => say(text(e)),
    );
  };
  return (
    <section className="card" aria-label={a.name || a.organization}>
      <h3>{a.name || a.organization}</h3>
      <p className="small">Azure DevOps · {a.organization}</p>
      <Text label="Name" value={a.name} set={(name) => change({ name })} />
      <SignInFields account={a} change={change} token={token} setToken={setToken} hasToken={hasToken} />
      <Check label="Read-only" hint="Hides the action buttons. A token then needs only read scopes." value={a.readOnly} set={(readOnly) => change({ readOnly })} />
      <div className="actions">
        <button type="button" onClick={test}>Check the sign-in</button>
        {removing ? (
          <>
            <span>Remove it, its sources and its saved token?</span>
            <button type="button" className="danger" onClick={() => setDraft((d) => d && { ...d, accounts: d.accounts.filter((x) => x.id !== a.id), sources: d.sources.filter((s) => s.account !== a.id) })}>Remove</button>
            <button type="button" onClick={() => setRemoving(false)}>Keep</button>
          </>
        ) : <button type="button" onClick={() => setRemoving(true)}>Remove…</button>}
      </div>
      <p className="small" role="status">{said}</p>
    </section>
  );
}

function Sources({ draft, setDraft }: { draft: Settings; setDraft: (s: Settings) => void }) {
  const [adding, setAdding] = useState<string>();
  const set = (s: Source) => setDraft({ ...draft, sources: draft.sources.map((x) => (x.id === s.id ? s : x)) });
  return (
    <>
      <p>A source is a project to watch. Each can have its own rules.</p>
      {draft.accounts.map((a) => (
        <section key={a.id} className="card" aria-label={a.name || a.organization}>
          <h3>{a.name || a.organization}</h3>
          {draft.sources.filter((s) => s.account === a.id).map((s) => (
            <details key={s.id}>
              <summary>{s.project} <span className="small">{s.repositories.length ? s.repositories.join(", ") : "all repositories"}{Object.keys(s.rules).length > 0 && " · own rules"}</span></summary>
              <Text label="Repositories" hint="One per line. Leave empty for all of them. Approvals you can act on always show." lines={3} value={lines(s.repositories)} set={(v) => set({ ...s, repositories: v ? unlines(v) : [] })} />
              <RuleFields part="rules" base={draft.rules} own={s.rules} set={(rules) => set({ ...s, rules })} />
              <h3>Notifications</h3>
              <RuleFields part="notifications" base={draft.rules} own={s.rules} set={(rules) => set({ ...s, rules })} />
              <button type="button" onClick={() => setDraft({ ...draft, sources: draft.sources.filter((x) => x.id !== s.id) })}>Stop watching {s.project}</button>
            </details>
          ))}
          {adding === a.id ? (
            <ProjectPicker account={a} have={draft.sources.filter((s) => s.account === a.id).map((s) => s.project)} cancel={() => setAdding(undefined)} done={(added) => { setDraft({ ...draft, sources: [...draft.sources, ...added] }); setAdding(undefined); }} />
          ) : <button type="button" onClick={() => setAdding(a.id)}>Add projects</button>}
        </section>
      ))}
    </>
  );
}

function About({ view, on, set }: { view: SettingsView; on: boolean; set: (v: boolean) => void }) {
  const [said, say] = useState("");
  const help = (page: string) => () => void call("open_help", { page });
  const check = () => {
    say("Checking…");
    void call<string | null>("check_update").then((v) => say(v ? "" : "Yepbar is up to date."), (e) => say(text(e)));
  };
  const install = () => {
    say("Downloading… Yepbar will restart.");
    void call("install_update").catch((e) => say(text(e)));
  };
  return (
    <>
      <p>Yepbar {view.version}</p>
      <Check label="Update automatically" hint="Asks github.com a few times a day. An update installs 5 minutes after it is found, unless you install it sooner." value={on} set={set} />
      <div className="actions">
        <button type="button" onClick={check}>Check now</button>
        {view.update && <button type="button" className="primary" onClick={install}>Install {view.update} and restart</button>}
      </div>
      <p className="small" role="status">{said}</p>
      <h3>Privacy</h3>
      <p>Yepbar has no server and collects nothing. It contacts only Azure DevOps (dev.azure.com, vssps.dev.azure.com, and app.vssps.visualstudio.com to list your organizations), and github.com for updates. The Azure CLI contacts Microsoft's sign-in itself.</p>
      <div className="actions">
        <button type="button" onClick={help("source")}>Source code</button>
        <button type="button" onClick={help("issues")}>Report a problem</button>
        <button type="button" onClick={() => void call("open_logs")}>Open the log folder</button>
      </div>
    </>
  );
}
