import { useEffect, useRef, useState } from "react";
import { call, text, type Dialog } from "./bridge";

const STRATEGIES: Record<string, string> = { squash: "Squash into one commit", noFastForward: "Merge commit", rebase: "Rebase and fast-forward", rebaseMerge: "Rebase, then merge commit" };
const VERBS = { approvePr: "Approve", completePr: "Complete", approveGate: "Approve", rejectGate: "Reject" };

/** The one place a write can start. Rust accepts each id once, and only after its own fresh check. */
export function ConfirmDialog({ dialog: d }: { dialog: Dialog }) {
  const box = useRef<HTMLDialogElement>(null);
  const yes = useRef<HTMLButtonElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const [comment, setComment] = useState("");
  const [error, setError] = useState<string>();
  const [sending, setSending] = useState(false);
  useEffect(() => {
    // Where the keyboard was, by row: the button itself may be replaced while the dialog is open.
    const before = document.activeElement as HTMLElement | null;
    const row = before?.closest<HTMLElement>("[data-key]")?.dataset.key;
    const el = box.current!;
    if (!el.open) el.showModal();
    (field.current ?? yes.current)?.focus();
    return () => {
      el.close();
      if (before?.isConnected) before.focus();
      else [...document.querySelectorAll<HTMLElement>("[data-key]")].find((r) => r.dataset.key === row)?.querySelector<HTMLElement>("button")?.focus();
    };
  }, []);
  useEffect(() => setSending(false), [d.id]);

  const missing = d.comment === "required" && !comment.trim();
  const ready = !!d.id && !d.checking && !d.error && !sending;
  const confirm = () => {
    if (!ready) return;
    if (missing) {
      setError("A reason is required to reject.");
      field.current?.focus();
      return;
    }
    setSending(true);
    void call("confirm_action", { id: d.id, comment }).catch((e) => {
      setSending(false);
      setError(text(e));
    });
  };
  const cancel = () => void call("cancel_action");

  return (
    <dialog ref={box} aria-labelledby="question" onCancel={(e) => { e.preventDefault(); cancel(); }}>
      <h2 id="question">{d.question}</h2>
      {d.subtitle && <p className="subtitle">{d.subtitle}</p>}
      {d.instructions && <p className="instructions">{d.instructions}</p>}
      {d.changed && <p className="note" role="alert">This changed since you confirmed, and nothing was sent. Check it again.</p>}
      {d.action === "completePr" && d.plan && (
        <dl>
          <dt>Merge</dt><dd>{STRATEGIES[d.plan.mergeStrategy ?? ""] ?? d.plan.mergeStrategy}</dd>
          <dt>Source branch</dt><dd>{d.plan.deletesSource ? <><b>Deleted</b>: {d.target}</> : `Kept: ${d.target}`}</dd>
          <dt>Linked work items</dt><dd>{d.plan.completesWorkItems ? "Completed" : "Not changed"}</dd>
        </dl>
      )}
      {d.comment !== "none" && (
        <label>
          {d.comment === "required" ? "Reason" : "Comment (optional)"}
          <textarea ref={field} rows={3} maxLength={1000} value={comment} aria-required={d.comment === "required"} aria-invalid={!!error} onChange={(e) => { setComment(e.target.value); setError(undefined); }} />
        </label>
      )}
      <p className="status" role="status">{d.checking ? "Checking the latest state…" : ""}</p>
      {(d.error ?? error) && <p className="note bad" role="alert">{d.error ?? error}</p>}
      <div className="actions">
        <button type="button" onClick={cancel}>{d.error ? "Close" : "Cancel"}</button>
        {!d.error && <button ref={yes} type="button" className={d.action === "rejectGate" ? "danger" : "primary"} aria-disabled={!ready} onClick={confirm}>{VERBS[d.action]}</button>}
      </div>
    </dialog>
  );
}
