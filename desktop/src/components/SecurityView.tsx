import { useEffect, useMemo, useState } from "react";
import { copyTextToClipboard } from "../lib/clipboard";
import {
  allFindings,
  fixPrompt,
  isIgnored,
  isSerious,
  isStrict,
  type SecurityEntry,
} from "../lib/security";
import { plural } from "../lib/tasks";
import { formatRelativeTime } from "../lib/time";
import type { DesktopSnapshot, SecurityFindingDto } from "../types/gary";
import { FindingCard, IgnoreFindingDialog } from "./Findings";

export interface SecurityViewProps {
  snapshot: DesktopSnapshot;
  onCheck: () => Promise<void>;
  onUpdateList: () => Promise<void>;
  onIgnore: (findingId: string, reason: string) => Promise<void>;
  onStopIgnoring: (findingId: string) => Promise<void>;
  onOpenReview: (taskId: string) => void;
  onNotify: (message: string) => void;
}

/** Long lists start short, so the serious ones stand out. */
const FIRST_SHOWN = 30;

const STATE_LABELS: Record<string, string> = {
  ok: "Checked",
  partial: "Partly checked",
  none: "Not checked",
};

function heading(scanned: boolean, serious: number, open: number): string {
  if (serious > 0) return `${plural(serious, "serious problem")} to fix`;
  if (open > 0) return `Nothing serious, ${plural(open, "smaller problem")}`;
  return scanned ? "No open problems in what Gary can check" : "Not checked yet";
}

export function SecurityView({
  snapshot,
  onCheck,
  onUpdateList,
  onIgnore,
  onStopIgnoring,
  onOpenReview,
  onNotify,
}: SecurityViewProps) {
  const [busy, setBusy] = useState<"check" | "list" | null>(null);
  const [showAll, setShowAll] = useState(false);
  const [showIgnored, setShowIgnored] = useState(false);
  const [ignoring, setIgnoring] = useState<SecurityFindingDto | null>(null);
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  useEffect(() => setNow(Date.now()), [snapshot.generated_at]);

  const { security } = snapshot;
  const entries = useMemo(() => allFindings(snapshot), [snapshot]);
  const open = entries.filter((e) => !isIgnored(e.finding));
  const ignored = entries.filter((e) => isIgnored(e.finding));
  const serious = open.filter((e) => isSerious(e.finding));
  const inProject = open.filter((e) => e.openTask === null);
  const shown = showAll ? open : open.slice(0, FIRST_SHOWN);
  const scanned = security.scanned_at !== null;

  async function run(kind: "check" | "list", action: () => Promise<void>, done: string) {
    setBusy(kind);
    try {
      await action();
      onNotify(done);
    } catch {
      // useGary shows the reason in the error banner.
    } finally {
      setBusy(null);
    }
  }

  async function copyFix(list: SecurityEntry[]) {
    const ok = await copyTextToClipboard(fixPrompt(snapshot, list));
    onNotify(
      ok
        ? "Copied the fix prompt. Paste it into your AI coding tool."
        : "Could not access the clipboard",
    );
  }

  function origin({ finding, openTask }: SecurityEntry): string {
    if (openTask) {
      const inReview = snapshot.tasks.some((t) => t.task_id === openTask && t.status === "review");
      return inReview ? `Added by ${openTask}, waiting in Review` : `Added by ${openTask}, not merged`;
    }
    if (finding.task_id) return `Added by ${finding.task_id}`;
    return finding.from_before ? "Already there at Gary's first check" : "";
  }

  const card = (entry: SecurityEntry) => {
    const { key, finding, openTask } = entry;
    const inReview = snapshot.tasks.some((t) => t.task_id === openTask && t.status === "review");
    const look = isSerious(finding) ? "gary-btn--primary" : "gary-btn--secondary";
    return (
      <FindingCard
        key={key}
        finding={finding}
        origin={origin(entry)}
        onIgnore={() => setIgnoring(finding)}
        onStopIgnoring={() => void onStopIgnoring(finding.finding_id).catch(() => undefined)}
      >
        {openTask && inReview ? (
          <button
            type="button"
            className={`gary-btn ${look}`}
            onClick={() => onOpenReview(openTask)}
          >
            Open review
          </button>
        ) : (
          <button
            type="button"
            className={`gary-btn ${look}`}
            onClick={() => void copyFix([entry])}
          >
            Copy fix prompt
          </button>
        )}
      </FindingCard>
    );
  };

  return (
    <section className="gary-view gary-security" aria-label="Security">
      <div className="gary-security__layout">
        <div className="gary-panel gary-security__main">
          <header className="gary-security__head">
            <div>
              <h2 className="gary-view-title">{heading(scanned, serious.length, open.length)}</h2>
              <p className="gary-panel-subtitle">
                {security.scanned_at !== null
                  ? `${plural(security.files, "file")} checked ${formatRelativeTime(security.scanned_at, now)}. `
                  : ""}
                Nothing leaves your computer.
              </p>
            </div>
            <div className="gary-security__actions">
              {inProject.length > 1 ? (
                <button
                  type="button"
                  className="gary-btn gary-btn--ghost"
                  onClick={() => void copyFix(inProject)}
                >
                  Copy project fix prompt
                </button>
              ) : null}
              <button
                type="button"
                className={`gary-btn ${scanned ? "gary-btn--secondary" : "gary-btn--primary"}`}
                disabled={busy !== null}
                onClick={() => void run("check", onCheck, "Security check finished")}
              >
                {busy === "check" ? "Checking…" : scanned ? "Check again" : "Check this project"}
              </button>
            </div>
          </header>

          {!isStrict(snapshot) ? (
            <div className="gary-alert gary-alert--amber">
              Serious problems only show a warning. You can make them stop a merge again in
              Settings.
            </div>
          ) : null}

          {open.length === 0 ? (
            <div className="gary-empty-state">
              {scanned
                ? "This does not prove that the app is safe. See what was not checked."
                : "Gary looks for passwords and keys in the code, dangerous code and risky settings."}
            </div>
          ) : (
            <ul className="gary-finding-list">{shown.map(card)}</ul>
          )}
          {open.length > shown.length ? (
            <button
              type="button"
              className="gary-btn gary-btn--ghost"
              onClick={() => setShowAll(true)}
            >
              Show {open.length - shown.length} more
            </button>
          ) : null}

          {ignored.length > 0 || security.fixed_count > 0 ? (
            <p className="gary-security__foot">
              {ignored.length > 0 ? (
                <button
                  type="button"
                  className="gary-link-btn"
                  aria-expanded={showIgnored}
                  onClick={() => setShowIgnored((v) => !v)}
                >
                  {showIgnored ? "Hide" : "Show"} {ignored.length} ignored
                </button>
              ) : null}
              {security.fixed_count > 0 ? (
                <span>{security.fixed_count} fixed since the first check</span>
              ) : null}
            </p>
          ) : null}
          {showIgnored && ignored.length > 0 ? (
            <ul className="gary-finding-list" aria-label="Ignored problems">
              {ignored.map(card)}
            </ul>
          ) : null}
        </div>

        <div className="gary-security__aside">
          <section className="gary-panel" aria-labelledby="security-checked">
            <h3 id="security-checked" className="gary-panel-title">
              What was checked
            </h3>
            <ul className="gary-check-list">
              {security.checks.map((c) => (
                <li key={c.id}>
                  <span
                    className={`gary-check-dot gary-check-dot--${c.state}`}
                    role="img"
                    aria-label={STATE_LABELS[c.state] ?? c.state}
                    title={STATE_LABELS[c.state]}
                  />
                  <div>
                    <strong>{c.title}</strong>
                    <span>{c.detail}</span>
                    {c.id === "packages" && security.can_update_list ? (
                      <button
                        type="button"
                        className="gary-link-btn"
                        disabled={busy !== null}
                        title="Downloads the public list of known flaws. Your code and package names are not sent."
                        onClick={() => void run("list", onUpdateList, "List of known flaws updated")}
                      >
                        {busy === "list" ? "Downloading…" : "Update list (uses the internet)"}
                      </button>
                    ) : null}
                  </div>
                </li>
              ))}
            </ul>
          </section>

          <section className="gary-panel" aria-labelledby="security-needs">
            <h3 id="security-needs" className="gary-panel-title">
              What this app must protect
            </h3>
            {security.needs.length > 0 ? (
              <ul className="gary-need-list">
                {security.needs.map((need) => (
                  <li key={need}>{need}</li>
                ))}
              </ul>
            ) : (
              <p className="gary-panel-subtitle">
                Not written down yet. The brainstorm asks about it and adds “Security needs” to the
                blueprint.
              </p>
            )}
          </section>
        </div>
      </div>

      {ignoring ? (
        <IgnoreFindingDialog
          finding={ignoring}
          onConfirm={async (reason) => {
            await onIgnore(ignoring.finding_id, reason);
            onNotify("Ignored. It stays in the list with your reason.");
          }}
          onClose={() => setIgnoring(null)}
        />
      ) : null}
    </section>
  );
}
