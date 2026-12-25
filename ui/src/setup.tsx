import { useEffect, useRef, useState, type ReactNode } from "react";
import { call, mac, signInLabel, taskbarLabel, text, type Account, type Connected, type Project, type Settings, type SettingsView, type Source } from "./bridge";
import { Check, Choice, Text } from "./settings";

const newId = () => crypto.randomUUID().slice(0, 8);
export const newSource = (account: string, project: string, repositories: string[] = []): Source => ({ id: newId(), account, project, repositories, rules: {} });

const SCOPES = ["Code: Read & write (Read is enough for a read-only account)", "Build: Read & execute", "Pipeline Resources: Use", "Identity: Read"];

export function SignInFields({ account: a, change, token, setToken, hasToken }: { account: Account; change: (c: Partial<Account>) => void; token: string; setToken: (t: string) => void; hasToken?: boolean }) {
  return (
    <>
      <Choice label="Sign in with" value={a.signIn} set={(signIn) => change({ signIn })} options={[["azure-cli", "The Azure CLI already on this computer"], ["pat", "An access token"]]} />
      {a.signIn === "azure-cli" ? (
        <Text label="Tenant (optional)" hint="Only if the organization belongs to a different Microsoft tenant than the one the CLI uses." value={a.tenant ?? ""} set={(t) => change({ tenant: t.trim() || null })} />
      ) : (
        <>
          <p>Create a token for <b>{a.organization}</b> with these scopes, then paste it here:</p>
          <ul className="plain">{SCOPES.map((s) => <li key={s}>{s}</li>)}</ul>
          <button type="button" className="link" onClick={() => void call("open_help", { page: "tokens", organization: a.organization })}>Open the token page</button>
          <Text label={hasToken ? "Replace the saved token" : "Access token"} type="password" hint={`Kept in ${mac ? "your Mac's Keychain" : "Windows Credential Manager"}. Yepbar never shows it again.`} value={token} set={setToken} />
        </>
      )}
    </>
  );
}

function Picks({ projects, picked, set }: { projects: Project[]; picked: Map<string, string[]>; set: (p: Map<string, string[]>) => void }) {
  const [find, setFind] = useState("");
  const change = (name: string, repos: string[] | undefined) => {
    const next = new Map(picked);
    if (repos) next.set(name, repos);
    else next.delete(name);
    set(next);
  };
  const shown = projects.filter((p) => picked.has(p.name) || p.name.toLowerCase().includes(find.toLowerCase()));
  return (
    <>
      {projects.length > 8 && <Text label="Find a project" value={find} set={setFind} />}
      <ul className="picks">
        {shown.map((p) => {
          const repos = picked.get(p.name);
          return (
            <li key={p.name}>
              <Check label={p.name} value={!!repos} set={(on) => change(p.name, on ? [] : undefined)} />
              {repos && p.repositories.length > 1 && (
                <details>
                  <summary className="small">{repos.length ? `${repos.length} of ${p.repositories.length} repositories` : "All repositories"}</summary>
                  {p.repositories.map((r) => (
                    <Check key={r} label={r} value={repos.includes(r)} set={(on) => change(p.name, on ? [...repos, r] : repos.filter((x) => x !== r))} />
                  ))}
                  <small>With none ticked, all of them are watched.</small>
                </details>
              )}
            </li>
          );
        })}
      </ul>
    </>
  );
}
const toSources = (account: string, picked: Map<string, string[]>) => [...picked].map(([p, r]) => newSource(account, p, r));

export function ProjectPicker({ account, have, done, cancel }: { account: Account; have: string[]; done: (s: Source[]) => void; cancel: () => void }) {
  const [projects, setProjects] = useState<Project[]>();
  const [error, setError] = useState<string>();
  const [picked, setPicked] = useState(new Map<string, string[]>());
  useEffect(() => {
    call<Connected>("connect", { account, token: null }).then((c) => setProjects(c.projects.filter((p) => !have.includes(p.name))), (e) => setError(text(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return (
    <div>
      {error ? <p className="note bad" role="alert">{error}</p> : !projects ? <p role="status">Reading projects…</p> : <Picks projects={projects} picked={picked} set={setPicked} />}
      <div className="actions">
        <button type="button" onClick={cancel}>Cancel</button>
        <button type="button" className="primary" aria-disabled={!picked.size} onClick={() => picked.size && done(toSources(account.id, picked))}>Add</button>
      </div>
    </div>
  );
}

/** The organizations the Azure CLI can see, or an address to paste. `address` is what either one gives. */
function Organization({ address, setAddress }: { address: string; setAddress: (a: string) => void }) {
  const [found, setFound] = useState<string[]>();
  const [why, setWhy] = useState<string>();
  const [pasting, setPasting] = useState(true);
  const box = useRef<HTMLDivElement>(null);
  const typed = useRef("");
  const hadFocus = useRef(false);
  typed.current = address;
  const look = () => {
    setWhy(undefined);
    setFound(undefined);
    call<string[]>("organizations").then((names) => {
      // Someone who has started typing keeps their address. Coming back keeps the choice.
      const pick = names.find((n) => n === typed.current) ?? (typed.current ? undefined : names[0]);
      if (pick) {
        hadFocus.current = !!box.current?.contains(document.activeElement);
        setPasting(false);
        setAddress(pick);
      }
      setFound(names);
    }, (e) => { setFound([]); setWhy(text(e)); });
  };
  useEffect(look, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (!pasting && hadFocus.current) box.current?.querySelector<HTMLInputElement>("input:checked")?.focus();
    hadFocus.current = false;
  }, [pasting]);
  const other = "?"; // Never an organization's name.
  return (
    <div ref={box}>
      {!!found?.length && (
        <Choice label="Which organization?" value={pasting ? other : address} set={(v) => { setPasting(v === other); setAddress(v === other ? "" : v); }}
          options={[...found.map((n): [string, string] => [n, n]), [other, "Another one"]]} />
      )}
      {pasting && <Text key="address" autoFocus label="Your Azure DevOps address" placeholder="https://dev.azure.com/your-organization" hint="Paste the address of your organization, or of any project or PR in it." value={address} set={setAddress} />}
      <p className="small" role="status">{!found && "Looking for your organizations…"}{why && `To choose from a list instead: ${why}`}{found && !found.length && !why && "The Azure CLI's sign-in has no organizations."}</p>
      {found && !found.length && <button type="button" className="link" onClick={look}>Look again</button>}
    </div>
  );
}

/** Address, sign-in, projects. Used on first run and when adding another account. */
export function AddAccount({ done, cancel, last = "Add" }: { done: (a: Account, s: Source[]) => void | Promise<void>; cancel?: () => void; last?: string }) {
  const [step, setStep] = useState(0);
  const [address, setAddress] = useState("");
  const [project, setProject] = useState<string | null>(null);
  const [account, setAccount] = useState<Account>({ id: newId(), provider: "azure-devops", name: "", organization: "", signIn: "azure-cli", tenant: null, readOnly: false });
  const [token, setToken] = useState("");
  const [found, setFound] = useState<Connected>();
  const [picked, setPicked] = useState(new Map<string, string[]>());
  const [error, setError] = useState<string>();
  const [busy, setBusy] = useState(false);

  const next = async () => {
    if (busy) return;
    setError(undefined);
    setBusy(true);
    try {
      if (step === 0) {
        const a = await call<{ organization: string; project: string | null }>("read_address", { text: address });
        setAccount({ ...account, organization: a.organization, name: a.organization });
        setProject(a.project);
        setStep(1);
      } else if (step === 1) {
        const c = await call<Connected>("connect", { account, token: account.signIn === "pat" ? token : null });
        const named = c.projects.find((p) => p.name.toLowerCase() === project?.toLowerCase());
        setToken("");
        setFound(c);
        setPicked(new Map(named ? [[named.name, []]] : []));
        setStep(2);
      } else if (picked.size) {
        await done(account, toSources(account.id, picked));
      }
    } catch (e) {
      setError(text(e));
    } finally {
      setBusy(false);
    }
  };
  return (
    <form onSubmit={(e) => { e.preventDefault(); void next(); }}>
      {step === 0 && <Organization address={address} setAddress={setAddress} />}
      {step === 1 && (
        <>
          <p>Organization: <b>{account.organization}</b></p>
          <SignInFields account={account} change={(c) => setAccount({ ...account, ...c })} token={token} setToken={setToken} />
          {account.signIn === "azure-cli" && <p className="small">Don't have it? <button type="button" className="link" onClick={() => void call("open_help", { page: "azure-cli" })}>Install the Azure CLI</button>, then run <code>az login</code>.</p>}
        </>
      )}
      {step === 2 && found && (
        <>
          <p role="status">Signed in as <b>{found.me.name}</b>. Which projects should Yepbar watch?</p>
          {found.projects.length ? <Picks projects={found.projects} picked={picked} set={setPicked} /> : <p className="note">This account can't see any projects.</p>}
        </>
      )}
      {error && <p className="note bad" role="alert">{error}</p>}
      <div className="actions">
        {step > 0 ? <button type="button" onClick={() => { setStep(step - 1); setError(undefined); }}>Back</button> : cancel && <button type="button" onClick={cancel}>Cancel</button>}
        <button type="submit" className="primary" aria-disabled={busy || (step === 2 && !picked.size)}>{busy ? "Checking…" : step === 2 ? last : "Next"}</button>
      </div>
    </form>
  );
}

function Step({ title, children }: { title: string; children: ReactNode }) {
  const top = useRef<HTMLHeadingElement>(null);
  useEffect(() => top.current?.focus(), []);
  return <><h1 ref={top} tabIndex={-1}>{title}</h1>{children}</>;
}

export function FirstRun({ view, save, done, error }: { view: SettingsView; save: (s: Settings) => Promise<boolean>; done: () => void; error?: string }) {
  const [step, setStep] = useState(0);
  const [settings, setSettings] = useState<Settings>({ ...view.settings, app: { ...view.settings.app, startAtSignIn: true } });
  const [counts, setCounts] = useState<{ reviewer: number; all: number }>();
  const [sent, setSent] = useState("");
  const added = (a: Account, s: Source[]) => {
    setSettings((x) => ({ ...x, accounts: [...x.accounts, a], sources: [...x.sources, ...s] }));
    setCounts(undefined);
    void call<{ reviewer: number; all: number }>("preview", { account: a, sources: s }).then(setCounts, () => {});
    setStep(1);
  };
  const app = (c: Partial<Settings["app"]>) => setSettings({ ...settings, app: { ...settings.app, ...c } });
  const n = (k: "reviewer" | "all") => (counts ? ` (${counts[k]} right now)` : "");
  return (
    <main className="first-run">
      {view.locked && <p className="note bad" role="alert">{view.locked}</p>}
      {view.note && <p className="note" role="status">{view.note}</p>}
      {step === 0 && (
        <Step key={0} title="Set up Yepbar">
          <p>Yepbar tells you when a pull request or a pipeline approval waits on you.</p>
          <AddAccount key={settings.accounts.length} done={added} last="Next" cancel={settings.accounts.length ? () => setStep(1) : undefined} />
        </Step>
      )}
      {step === 1 && (
        <Step key={1} title="What should count as waiting on you?">
          <Choice label="Pull requests" value={settings.rules.scope} set={(scope) => setSettings({ ...settings, rules: { ...settings.rules, scope } })}
            options={[["reviewer", `Those where I, or a group I'm in, am a reviewer${n("reviewer")}`], ["all", `Every active PR${n("all")}`]]} />
          <p>Approvals you can act on always count.</p>
          <Check label={signInLabel} value={settings.app.startAtSignIn} set={(startAtSignIn) => app({ startAtSignIn })} />
          <Check label={taskbarLabel} value={settings.app.taskbarButton} set={(taskbarButton) => app({ taskbarButton })} />
          {error && <p className="note bad" role="alert">{error}</p>}
          <div className="actions">
            <button type="button" onClick={() => setStep(0)}>Add another account</button>
            <button type="button" className="primary" onClick={() => void save(settings).then((ok) => ok && setStep(2))}>Save and start watching</button>
          </div>
        </Step>
      )}
      {step === 2 && (
        <Step key={2} title="Yepbar is watching">
          <ol className="plain">
            <li>
              <button type="button" onClick={() => void call("test_notification").then(() => setSent("Sent. Did you see it? If not, check Do Not Disturb."), (e) => setSent(text(e)))}>Send a test notification</button>
              <p className="small" role="status">{sent}</p>
            </li>
            <li>
              {mac ? (
                <p>Yepbar's tick is in the menu bar. To keep approval notifications on screen until you answer, choose the persistent style for Yepbar in System Settings, under Notifications.</p>
              ) : (
                <>
                  <p>Windows puts new icons behind the <b>^</b> on the taskbar. Drag Yepbar's tick out of there to keep the count in sight.</p>
                  <button type="button" className="link" onClick={() => void call("open_help", { page: "taskbar" })}>Or turn it on in taskbar settings</button>
                </>
              )}
            </li>
          </ol>
          <div className="actions"><button type="button" className="primary" onClick={done}>Finish</button></div>
        </Step>
      )}
    </main>
  );
}
