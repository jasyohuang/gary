import { useEffect, useId, useState, type FormEvent, type ReactNode } from "react";
import { isIgnored, isSerious, place } from "../lib/security";
import type { SecurityFindingDto } from "../types/gary";

export interface FindingCardProps {
  finding: SecurityFindingDto;
  /** Where the problem came from. */
  origin?: string;
  onIgnore: () => void;
  onStopIgnoring: () => void;
  /** Buttons that belong to the view, shown last. */
  children?: ReactNode;
}

/** One security problem. The code and the reason stay folded until asked for. */
export function FindingCard({
  finding,
  origin,
  onIgnore,
  onStopIgnoring,
  children,
}: FindingCardProps) {
  const [open, setOpen] = useState(false);
  const detailsId = useId();
  const ignored = isIgnored(finding);
  const serious = isSerious(finding);
  const tone = ignored ? "ignored" : serious ? "must" : "should";

  return (
    <li className={`gary-finding gary-finding--${tone}`}>
      <div className="gary-finding__row">
        <div className="gary-finding__text">
          <strong>
            <span className={`gary-finding__mark gary-finding__mark--${tone}`}>
              {ignored ? "Ignored" : serious ? "Must fix" : "Should fix"}
            </span>{" "}
            {finding.title}
          </strong>
          <span>
            <code className="gary-code-inline">{place(finding)}</code> {origin}
          </span>
          {ignored ? <span>Ignored because: {finding.ignored_reason}</span> : null}
        </div>
        <div className="gary-finding__buttons">
          <button
            type="button"
            className="gary-btn gary-btn--ghost"
            aria-expanded={open}
            aria-controls={detailsId}
            onClick={() => setOpen((v) => !v)}
          >
            {open ? "Hide details" : "Details"}
          </button>
          {ignored ? (
            <button type="button" className="gary-btn gary-btn--ghost" onClick={onStopIgnoring}>
              Stop ignoring
            </button>
          ) : (
            <button type="button" className="gary-btn gary-btn--ghost" onClick={onIgnore}>
              Ignore…
            </button>
          )}
          {ignored ? null : children}
        </div>
      </div>
      {open ? (
        <div id={detailsId} className="gary-finding__details">
          {finding.snippet ? <pre className="gary-finding__code">{finding.snippet}</pre> : null}
          {finding.why ? (
            <p>
              <strong>Why it matters:</strong> {finding.why}
            </p>
          ) : null}
          {finding.fix ? (
            <p>
              <strong>How to fix it:</strong> {finding.fix}
            </p>
          ) : null}
          <p className="gary-muted">
            {foundBy(finding.source)}
            {finding.owasp ? ` · OWASP Top 10 ${finding.owasp}` : ""} · ID {finding.finding_id}
          </p>
        </div>
      ) : null}
    </li>
  );
}

function foundBy(source: string): string {
  switch (source) {
    case "gary":
      return "Found by Gary's own check";
    case "ai":
      return "Found by the AI review";
    case "osv-scanner":
      return "Found by OSV-Scanner";
    case "betterleaks":
      return "Found by Betterleaks";
    default:
      return `Found by ${source}`;
  }
}

export interface IgnoreFindingDialogProps {
  finding: SecurityFindingDto;
  onConfirm: (reason: string) => Promise<void>;
  onClose: () => void;
}

export function IgnoreFindingDialog({ finding, onConfirm, onClose }: IgnoreFindingDialogProps) {
  const titleId = useId();
  const [reason, setReason] = useState("");
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !busy) onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [busy, onClose]);

  async function submit(event: FormEvent) {
    event.preventDefault();
    if (!reason.trim()) {
      setProblem("Say why this can be ignored.");
      return;
    }
    setBusy(true);
    setProblem(null);
    try {
      await onConfirm(reason.trim());
      onClose();
    } catch (err) {
      setProblem(err instanceof Error ? err.message : String(err));
      setBusy(false);
    }
  }

  return (
    <div
      className="gary-modal-backdrop"
      role="presentation"
      onClick={() => {
        if (!busy) onClose();
      }}
    >
      <div
        className="gary-modal gary-gate-modal gary-gate-modal--rethink"
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="gary-modal__header">
          <h3 id={titleId}>Ignore this problem</h3>
        </div>
        <form className="gary-modal__body" onSubmit={(e) => void submit(e)}>
          <p className="gary-modal__subtitle">
            <strong>{finding.title}</strong> in{" "}
            <code className="gary-code-inline">{place(finding)}</code>
          </p>
          <p className="gary-modal__hint">
            For false alarms, or a risk you accept. It stops blocking work, and stays in the list
            with your reason.
          </p>
          <label className="gary-field">
            <span className="gary-field__label">Why can it be ignored? (required)</span>
            <textarea
              className="gary-textarea"
              rows={3}
              value={reason}
              onChange={(e) => setReason(e.target.value)}
              disabled={busy}
              autoFocus
            />
          </label>
          {problem ? (
            <div className="gary-alert gary-alert--red" role="alert">
              {problem}
            </div>
          ) : null}
          <div className="gary-modal__footer">
            <button
              type="button"
              className="gary-btn gary-btn--ghost"
              onClick={onClose}
              disabled={busy}
            >
              Cancel
            </button>
            <button type="submit" className="gary-btn gary-btn--warn" disabled={busy}>
              {busy ? "Saving…" : "Ignore it"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
