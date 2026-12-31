import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { call, onChange, text, type Action, type PrRow, type RowButton, type RunRow, type State, type Update, type View, mac } from "./bridge";
import { ConfirmDialog } from "./dialog";
import { Icon, Logo } from "./icons";

const STATE_NAMES: Record<State, string> = { next: "Waiting", stopped: "Stopped", "in-progress": "In progress", done: "Ready", "not-started": "Not started" };
const REVIEWS: Partial<Record<PrRow["myReview"], string>> = {
  approved: "You approved", approvedWithSuggestions: "You approved with suggestions", waitingForAuthor: "You are waiting for the author",
  rejected: "You rejected", declined: "You declined to review",
};

export function useTheme(theme: string | undefined) {
  useEffect(() => {
    if (theme) document.documentElement.dataset.theme = theme;
  }, [theme]);
}

function useNow(every: number) {
  const [now, set] = useState(Date.now);
  useEffect(() => {
    const t = setInterval(() => document.hidden || set(Date.now()), every);
    return () => clearInterval(t);
  }, [every]);
  return now;
}

export function ago(ms: number) {
  const s = Math.max(0, Math.round(ms / 1000));
  return s < 90 ? `${s} s` : s < 5400 ? `${Math.round(s / 60)} min` : `${Math.round(s / 3600)} h`;
}
export function elapsed(ms: number) {
  const m = Math.max(0, Math.floor(ms / 60000));
  return m < 60 ? `${m}m` : `${Math.floor(m / 60)}h ${String(m % 60).padStart(2, "0")}m`;
}

/** The day and time, with the year only when it isn't this one. */
export function when(ms: number) {
  const d = new Date(ms);
  const year = d.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
  return d.toLocaleString([], { year, month: "short", day: "numeric", hour: "numeric", minute: "2-digit" });
}
/** Oldest first. One without a time comes last. */
const byAge = (a: PrRow | RunRow, b: PrRow | RunRow) => (a.createdAt ?? Number.MAX_VALUE) - (b.createdAt ?? Number.MAX_VALUE);

export function clock(ms: number) {
  const s = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
}

/** Links are buttons: Rust opens the address, and the window itself can never go there. */
export function Link({ url, children, label }: { url: string; children: ReactNode; label?: string }) {
  return (
    <button type="button" role="link" className="link" aria-label={label} onClick={() => void call("open_link", { url }).catch(() => {})}>
      {children}
    </button>
  );
}

function Created({ row: r }: { row: PrRow | RunRow }) {
  if (!r.waiting || r.createdAt === null) return null;
  return <div className="line small">Created <time dateTime={new Date(r.createdAt).toISOString()}>{when(r.createdAt)}</time></div>;
}

function Dot({ state, stale }: { state: State; stale: boolean }) {
  return <span className={`dot ${state}${stale ? " stale" : ""}`} role="img" aria-label={STATE_NAMES[state]} title={STATE_NAMES[state]} />;
}

function Buttons({ row, about, buttons, act }: { row: string; about: string; buttons: RowButton[]; act: (key: string, action: Action) => void }) {
  if (!buttons.length) return null;
  const approvable = buttons.some((b) => b.action === "approvePr");
  const look = (action: Action) => (action === "rejectGate" ? "danger" : action === "completePr" && !approvable ? "primary filled" : "primary");
  const why = [...new Set(buttons.filter((b) => b.off && !b.busy).map((b) => b.off))];
  return (
    <div className="actions">
      {buttons.map((b) => (
        // Not `disabled`: that would drop the keyboard focus when a refresh turns it off.
        <button
          key={b.action} type="button" className={look(b.action)} aria-disabled={!!b.off}
          aria-label={`${b.label} ${about}`} title={b.off ?? undefined} onClick={() => !b.off && act(row, b.action)}
        >
          {b.label}
        </button>
      ))}
      {why.map((w) => <span key={w} className="why">{w}</span>)}
    </div>
  );
}

type RowProps<T> = { row: T; where: string; open: boolean; toggle: (key: string) => void; act: (key: string, action: Action) => void };

// Drawn again only when something in it changes, not each second with the clock.
const Pr = memo(function Pr({ row: p, where, open, toggle, act }: RowProps<PrRow>) {
  const review = REVIEWS[p.myReview];
  return (
    <li className={`row ${p.state}${p.stale ? " stale" : ""}`} data-key={p.key} data-waiting={p.waiting || undefined}>
      <Dot state={p.state} stale={p.stale} />
      <div className="body">
        <div className="line small">
          {where && <span className="where">{where}</span>}
          <span>{p.repo}</span> <Link url={p.url} label={`Pull request ${p.number}`}>#{p.number}</Link>
        </div>
        <button type="button" className="title" aria-expanded={open} onClick={() => toggle(p.key)}>{p.title}</button>
        <div className="line small">
          {p.author} → {p.target}
          {p.workItem && <> · {p.workItemUrl ? <Link url={p.workItemUrl} label={`Work item ${p.workItem}`}>#{p.workItem}</Link> : <>#{p.workItem}</>}</>}
        </div>
        <Created row={p} />
        <div className="tags">
          {p.draft && <span className="tag">Draft</span>}
          {review && <span className="tag">{review}</span>}
          {p.autoComplete && <span className="tag">Auto-complete</span>}
          {!open && p.issues.map((i, n) => <span key={n} className={`tag ${i.tone}`}>{i.text}</span>)}
        </div>
        {open && (
          <ul className="issues" aria-label="Issues">
            {p.issues.length === 0 && <li>No issues</li>}
            {p.issues.map((i, n) => <li key={n} className={i.tone}>{i.url ? <Link url={i.url}>{i.text}</Link> : i.text}</li>)}
          </ul>
        )}
        <Buttons row={p.key} about={`${p.repo} #${p.number}`} buttons={p.buttons} act={act} />
        {p.message && <p className="message" role="status">{p.message}</p>}
      </div>
    </li>
  );
});

const Run = memo(function Run({ row: r, where, age, act }: Omit<RowProps<RunRow>, "open" | "toggle"> & { age: string | null }) {
  return (
    <li className={`row ${r.state}${r.stale ? " stale" : ""}`} data-key={r.key} data-waiting={r.waiting || undefined}>
      <Dot state={r.state} stale={r.stale} />
      <div className="body">
        <div className="line small">
          {where && <span className="where">{where}</span>}
          <span>{r.pipeline}</span> <Link url={r.url} label={`Run ${r.number}`}>#{r.number}</Link>
        </div>
        <div className="title">{r.label}</div>
        <div className="line small">
          {[r.repo && r.branch ? `${r.repo}:${r.branch}` : r.branch, r.requestedBy && `queued by ${r.requestedBy}`, age].filter(Boolean).join(" · ")}
        </div>
        <Created row={r} />
        {r.gate && !r.waiting && (
          <div className="line small">Waits on: {r.waitsOn.join(", ") || "someone else"}. <Link url={r.url}>Open in {r.platform}</Link></div>
        )}
        <Buttons row={r.key} about={`${r.pipeline} #${r.number}`} buttons={r.buttons} act={act} />
        {r.message && <p className="message" role="status">{r.message}</p>}
      </div>
    </li>
  );
});

function UpdateButton({ update: u, now, failed }: { update: Update; now: number; failed: (why: string) => void }) {
  const left = u.at === null ? 0 : u.at - now;
  const when = left > 0 ? `It installs by itself in ${clock(left)}.` : u.at === null ? "" : "It installs by itself once settings and questions are closed.";
  return (
    <button
      type="button" className="primary update" aria-disabled={u.installing} title={u.installing ? "Yepbar will restart" : `Install Yepbar ${u.version} and restart now. ${when}`.trim()}
      onClick={() => !u.installing && void call("install_update").catch((e) => failed(text(e)))}
    >
      {u.installing ? "Updating…" : left > 0 ? `Update ${clock(left)}` : "Update"}
    </button>
  );
}

type Filters = { account: string; source: string; repo: string };
const NO_FILTERS: Filters = { account: "", source: "", repo: "" };
function savedFilters(): Filters {
  try {
    return { ...NO_FILTERS, ...JSON.parse(localStorage.getItem("filters") ?? "{}") };
  } catch {
    return NO_FILTERS;
  }
}

function Filter({ name, value, options, set }: { name: string; value: string; options: string[]; set: (v: string) => void }) {
  // Keep a remembered choice visible even when nothing matches it right now, so it can be cleared.
  const all = [...new Set(value ? [...options, value] : options)].sort((a, b) => a.localeCompare(b));
  if (all.length < 2 && !value) return null;
  return (
    <select aria-label={`Filter by ${name}`} value={value} onChange={(e) => set(e.target.value)}>
      <option value="">All {name === "repository" ? "repositories" : `${name}s`}</option>
      {all.map((o) => <option key={o}>{o}</option>)}
    </select>
  );
}

export function Panel() {
  const [view, setView] = useState<View>();
  const [open, setOpen] = useState<Set<string>>(new Set());
  const [filters, setFilters] = useState(savedFilters);
  const [problem, setProblem] = useState<string>();
  const now = useNow(1000);
  const list = useRef<HTMLElement>(null);
  const load = useCallback(() => void call<View>("view").then(setView).catch(() => {}), []);
  useEffect(() => {
    load();
    return onChange(load);
  }, [load]);
  useTheme(view?.theme);

  const toggle = useCallback((key: string) => setOpen((o) => {
    const next = new Set(o);
    if (!next.delete(key)) next.add(key);
    return next;
  }), []);
  const act = useCallback((key: string, action: Action) => {
    setProblem(undefined);
    void call("open_action", { key, action }).catch((e) => setProblem(text(e)));
  }, []);
  const pick = (change: Partial<Filters>) => setFilters((f) => {
    const next = { ...f, ...change };
    localStorage.setItem("filters", JSON.stringify(next));
    return next;
  });

  useEffect(() => {
    const press = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !document.querySelector("dialog[open]")) void call("close_panel");
      if (e.key === "F5" || (e.ctrlKey && e.key.toLowerCase() === "r")) {
        e.preventDefault();
        void call("refresh");
      }
    };
    addEventListener("keydown", press);
    return () => removeEventListener("keydown", press);
  }, []);

  // A notification asked for one row. Show it once, even if a filter would hide it.
  const focus = view?.focus;
  const done = useRef(0);
  useLayoutEffect(() => {
    if (!focus || done.current === focus.n) return;
    const row = [...(list.current?.querySelectorAll<HTMLElement>("[data-key]") ?? [])].find((r) => r.dataset.key === focus.key);
    if (!row) return;
    done.current = focus.n;
    row.scrollIntoView({ block: "center" });
    row.classList.add("found");
    row.querySelector<HTMLElement>(".actions button, .title, button")?.focus({ preventScroll: true });
  });

  const s = view?.snapshot;
  const shown = useMemo(() => {
    const keep = (r: PrRow | RunRow) =>
      r.key === focus?.key ||
      ((!filters.account || r.account === filters.account) && (!filters.source || r.project === filters.source) && (!filters.repo || r.repo === filters.repo));
    const [prs, runs] = [s?.prs.filter(keep) ?? [], s?.runs.filter(keep) ?? []];
    return {
      mine: [...runs.filter((r) => r.waiting), ...prs.filter((p) => p.waiting)].sort(byAge),
      prs: prs.filter((p) => !p.waiting), runs: runs.filter((r) => !r.waiting),
      hidden: (s ? s.prs.length + s.runs.length : 0) - prs.length - runs.length,
    };
  }, [s, filters, focus?.key]);
  if (!view || !s) return <main className="panel" aria-busy="true" />;

  const all = [...s.prs, ...s.runs];
  const manyAccounts = s.accounts.length > 1;
  const manyProjects = new Set(all.map((r) => r.project)).size > 1;
  const where = (r: PrRow | RunRow) => (manyAccounts ? `${r.account} / ${r.project}` : manyProjects ? r.project : "");
  const waiting = s.waitingPrs + s.waitingApprovals;
  const pr = (p: PrRow) => <Pr key={p.key} row={p} where={where(p)} open={open.has(p.key)} toggle={toggle} act={act} />;
  const run = (r: RunRow) => <Run key={r.key} row={r} where={where(r)} age={r.since ? elapsed(now - r.since) : null} act={act} />;
  const titleBar = view.window && !mac;
  const empty = (words: string) => <p className="empty">{s.loaded ? words : "Loading…"}</p>;

  return (
    <main className="panel" ref={list}>
      <header className={titleBar ? "title-bar" : undefined}>
        <Logo />
        <div>
          <h1>Yepbar</h1>
          <span className="small">{s.updatedAt ? `Updated ${ago(now - s.updatedAt)} ago` : "Not updated yet"}{s.stale && " · stale"}</span>
        </div>
        {view.update && <UpdateButton update={view.update} now={now} failed={setProblem} />}
        <button type="button" className="icon" aria-label="Refresh" title="Refresh" aria-busy={s.refreshing} onClick={() => void call("refresh")}><Icon name="refresh" spin={s.refreshing} /></button>
        {!view.window && (
          <button type="button" className="icon" aria-label="Keep open" title={view.pinned ? "Stop keeping open" : "Keep open"} aria-pressed={view.pinned} onClick={() => void call("set_pinned", { pinned: !view.pinned })}><Icon name="pin" /></button>
        )}
        <button type="button" className="icon" aria-label="Settings" title="Settings" onClick={() => void call("open_settings")}><Icon name="settings" /></button>
        {titleBar && (
          <>
            <button type="button" className="icon" aria-label="Minimize" title="Minimize" onClick={() => void call("close_panel")}><Icon name="minimize" /></button>
            <button type="button" className="icon close" aria-label="Close" title="Close" onClick={() => void call("close_panel")}><Icon name="close" /></button>
          </>
        )}
      </header>

      <div className="notes">
        {(problem ?? view.notice) && <p className="note" role="alert">{problem ?? view.notice}</p>}
        {s.notes.map((n, i) => <p key={i} className={`note ${n.signIn ? "sign-in" : ""}`} role="status">{manyAccounts && <b>{n.account}: </b>}{n.text}</p>)}
        {s.pausedUntil && (
          <p className="note">
            Notifications are paused until {new Date(s.pausedUntil).toLocaleTimeString([], { hour: "numeric", minute: "2-digit" })}.{" "}
            <button type="button" className="link" onClick={() => void call("resume")}>Resume</button>
          </p>
        )}
      </div>

      <div className="filters">
        <Filter name="account" value={filters.account} options={s.accounts.map((a) => a.name)} set={(account) => pick({ account })} />
        <Filter name="project" value={filters.source} options={all.map((r) => r.project)} set={(source) => pick({ source })} />
        <Filter name="repository" value={filters.repo} options={all.flatMap((r) => r.repo ?? [])} set={(repo) => pick({ repo })} />
        {shown.hidden > 0 && <button type="button" className="link small" onClick={() => pick(NO_FILTERS)}>Show {shown.hidden} hidden</button>}
      </div>

      <section aria-labelledby="mine">
        <h2 id="mine">Waiting on me ({waiting})</h2>
        {shown.mine.length === 0 && empty(waiting ? "Hidden by your filters" : "Nothing is waiting on you")}
        <ul>{shown.mine.map((r) => ("pipeline" in r ? run(r) : pr(r)))}</ul>
      </section>
      <section aria-labelledby="prs">
        <h2 id="prs">Pull requests ({shown.prs.length})</h2>
        {shown.prs.length === 0 && empty(shown.mine.some((r) => !("pipeline" in r)) ? "No other active PRs" : "No active PRs")}
        <ul>{shown.prs.map(pr)}</ul>
      </section>
      <section aria-labelledby="runs">
        <h2 id="runs">Pipelines ({shown.runs.length})</h2>
        {shown.runs.length === 0 && empty(shown.mine.some((r) => "pipeline" in r) ? "No other pipelines running or queued" : "No pipelines running or queued")}
        <ul>{shown.runs.map(run)}</ul>
      </section>
      {s.dialog && <ConfirmDialog key={s.dialog.key + s.dialog.action} dialog={s.dialog} />}
    </main>
  );
}
