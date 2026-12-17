import { useEffect, useRef, useState } from "react";
import type {
  DesktopSnapshot,
  PetDto,
  SessionDto,
  TakeoverRequestDto,
  TaskDto,
} from "../types/gary";
import { GaryPet } from "./GaryPet";
import {
  AlertIcon,
  ArrowRightIcon,
  BookOpenIcon,
  CheckIcon,
  CopyIcon,
  SparklesIcon,
} from "./Icons";
import type { DesktopTab } from "./Sidebar";

export interface PulseViewProps {
  snapshot: DesktopSnapshot;
  onFeedGary: () => void | Promise<PetDto | void>;
  onPatGary: () => void | Promise<PetDto | void>;
  onCycleGaryHat: () => void | Promise<PetDto | void>;
  onApproveTakeover: (requestId: number) => void | Promise<TakeoverRequestDto | void>;
  onDenyTakeover: (requestId: number) => void | Promise<TakeoverRequestDto | void>;
  onNavigateTab?: (tab: DesktopTab) => void;
  hideInlineTakeoverBanner?: boolean;
  onInspectTask?: (taskId: string, preferredTab?: "board" | "gate") => void;
  onInspectFile?: (filePath: string) => void;
  onNotify?: (message: string) => void;
}

interface DirtyTouchItem {
  label: string;
  filePath: string;
}

async function copyPromptToClipboard(text: string): Promise<boolean> {
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fallback below
    }
  }
  if (typeof document !== "undefined") {
    try {
      const textarea = document.createElement("textarea");
      textarea.value = text;
      textarea.setAttribute("readonly", "true");
      textarea.style.position = "fixed";
      textarea.style.opacity = "0";
      document.body.appendChild(textarea);
      textarea.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(textarea);
      return ok;
    } catch {
      return false;
    }
  }
  return false;
}

function formatRelativeTime(timestampMs: number, referenceMs: number): string {
  if (!timestampMs) return "—";
  const diffSec = Math.max(0, Math.floor((referenceMs - timestampMs) / 1000));
  if (diffSec < 5) return "just now";
  if (diffSec < 60) return `${diffSec}s ago`;
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h ago`;
  return `${Math.floor(diffHr / 24)}d ago`;
}

function getCount(snapshot: DesktopSnapshot, status: string): number {
  if (typeof snapshot.counts[status] === "number") {
    return snapshot.counts[status];
  }
  return snapshot.tasks.filter((t) => t.status === status).length;
}

function getDirtyTouches(
  session: SessionDto,
  task: TaskDto | undefined,
  snapshot: DesktopSnapshot,
): DirtyTouchItem[] {
  const byLabel = new Map<string, DirtyTouchItem>();
  if (task) {
    for (const mod of task.modules) {
      byLabel.set(mod, { label: mod, filePath: mod });
    }
    for (const node of snapshot.radar_nodes) {
      if (node.touching_tasks.includes(task.task_id)) {
        byLabel.set(node.file_path, {
          label: node.file_path,
          filePath: node.file_path,
        });
      }
    }
  }
  for (const lock of snapshot.locks) {
    if (
      lock.owner_session_id === session.session_id ||
      (task && lock.task_id === task.task_id)
    ) {
      const label = `${lock.module_path} (locked)`;
      byLabel.set(label, { label, filePath: lock.module_path });
    }
  }
  return Array.from(byLabel.values());
}

export function PulseView({
  snapshot,
  onFeedGary,
  onPatGary,
  onCycleGaryHat,
  onApproveTakeover,
  onDenyTakeover,
  onNavigateTab,
  hideInlineTakeoverBanner = false,
  onInspectTask,
  onInspectFile,
  onNotify,
}: PulseViewProps) {
  const [takeoverBusy, setTakeoverBusy] = useState<"approve" | "deny" | null>(
    null,
  );
  const [showAllSessions, setShowAllSessions] = useState(false);
  const [copiedPrompt, setCopiedPrompt] = useState<"brainstorm" | "mastermind" | null>(
    null,
  );
  const copyTimerRef = useRef<number | null>(null);

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
    };
  }, []);

  const taskMap = new Map<string, TaskDto>(
    snapshot.tasks.map((t) => [t.task_id, t]),
  );

  const aliveSessions = snapshot.sessions.filter((s) => s.is_alive);
  const liveMasterminds = aliveSessions.filter((s) => s.role === "mastermind");
  const liveWorkers = aliveSessions.filter((s) => s.role === "worker");
  const busyWorkers = liveWorkers.filter(
    (s) => s.status === "working" || s.status === "coding" || s.status === "testing",
  );

  const readyCount = getCount(snapshot, "ready");
  const inProgressCount = getCount(snapshot, "in_progress");
  const reviewCount = getCount(snapshot, "review");
  const doneCount = getCount(snapshot, "done");
  const collisionCount = snapshot.collisions.length;

  const visibleSessions = showAllSessions
    ? snapshot.sessions
    : aliveSessions.length > 0
      ? aliveSessions
      : snapshot.sessions.slice(0, 6);

  const sortedSessions = [...visibleSessions].sort((a, b) => {
    if (a.is_alive !== b.is_alive) return a.is_alive ? -1 : 1;
    if (a.role === "mastermind" && b.role !== "mastermind") return -1;
    if (b.role === "mastermind" && a.role !== "mastermind") return 1;
    return b.last_seen - a.last_seen;
  });

  const pendingTakeover = snapshot.pending_takeover;
  const doc = snapshot.mastermind_doc;
  const recentLog = [...snapshot.mastermind_log]
    .sort((a, b) => b.created_at - a.created_at)
    .slice(0, 6);

  async function handleTakeoverAction(action: "approve" | "deny", requestId: number) {
    if (takeoverBusy) return;
    try {
      setTakeoverBusy(action);
      if (action === "approve") {
        await onApproveTakeover(requestId);
      } else {
        await onDenyTakeover(requestId);
      }
    } finally {
      setTakeoverBusy(null);
    }
  }

  async function handleCopyOnboardingPrompt(kind: "brainstorm" | "mastermind") {
    const prompt =
      kind === "brainstorm"
        ? `Follow the \`gary-brainstorm\` skill for repository \`${snapshot.repo_root}\`. Interview me about goals, architecture, and constraints, then write the blueprint to \`docs/BLUEPRINT.md\`.`
        : `Follow the \`gary-mastermind\` skill for repository \`${snapshot.repo_root}\`${
            snapshot.blueprint_path
              ? ` using blueprint \`${snapshot.blueprint_path}\``
              : ""
          }. Register a mastermind session, plan tasks and module locks with \`gary/plan_tasks\`, and return worker starter prompts.`;

    const ok = await copyPromptToClipboard(prompt);
    if (ok) {
      setCopiedPrompt(kind);
      if (copyTimerRef.current !== null) {
        window.clearTimeout(copyTimerRef.current);
      }
      copyTimerRef.current = window.setTimeout(() => {
        setCopiedPrompt(null);
      }, 2000);
      onNotify?.(
        kind === "brainstorm"
          ? "Copied gary-brainstorm prompt"
          : "Copied gary-mastermind prompt",
      );
    } else {
      onNotify?.("Could not access clipboard");
    }
  }

  return (
    <div className="gary-pulse-view">
      {pendingTakeover && !hideInlineTakeoverBanner ? (
        <section
          className="gary-takeover-banner"
          role="region"
          aria-label="Pending Mastermind takeover request"
        >
          <div className="gary-takeover-banner-content">
            <div className="gary-takeover-banner-title">
              <span
                style={{
                  color: "var(--gary-warn)",
                  display: "inline-flex",
                  alignItems: "center",
                }}
              >
                <AlertIcon />
              </span>
              <strong>Mastermind Takeover Requested</strong>
              <span className="gary-pill gary-pill--warn">
                #{pendingTakeover.request_id}
              </span>
            </div>
            <p className="gary-takeover-banner-desc">
              <strong>
                {pendingTakeover.challenger_client} (
                {pendingTakeover.challenger_model})
              </strong>{" "}
              wants to take over the Mastermind lease from{" "}
              <strong>
                {pendingTakeover.current_client} (
                {pendingTakeover.current_model ?? "unknown"})
              </strong>
              .
            </p>
            {pendingTakeover.reason ? (
              <p className="gary-takeover-banner-reason">
                Reason: {pendingTakeover.reason}
              </p>
            ) : null}
          </div>

          <div className="gary-takeover-banner-actions">
            <button
              type="button"
              className="gary-btn gary-btn--primary"
              disabled={takeoverBusy !== null}
              onClick={() =>
                void handleTakeoverAction("approve", pendingTakeover.request_id)
              }
            >
              {takeoverBusy === "approve" ? "Approving…" : "Approve Takeover"}
            </button>
            <button
              type="button"
              className="gary-btn gary-btn--danger"
              disabled={takeoverBusy !== null}
              onClick={() =>
                void handleTakeoverAction("deny", pendingTakeover.request_id)
              }
            >
              {takeoverBusy === "deny" ? "Denying…" : "Deny"}
            </button>
          </div>
        </section>
      ) : null}

      {snapshot.tasks.length === 0 ? (
        <section
          className="gary-panel gary-onboarding-card"
          aria-labelledby="onboarding-heading"
          style={{
            borderColor: "var(--gary-accent-border)",
            background:
              "linear-gradient(135deg, var(--gary-accent-soft), var(--gary-surface) 55%)",
            display: "flex",
            flexDirection: "column",
            gap: 12,
          }}
        >
          <div
            style={{
              display: "flex",
              alignItems: "flex-start",
              justifyContent: "space-between",
              gap: 12,
              flexWrap: "wrap",
            }}
          >
            <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
              <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                <span
                  style={{
                    color: "var(--gary-accent)",
                    display: "inline-flex",
                    alignItems: "center",
                  }}
                >
                  <SparklesIcon />
                </span>
                <h2 id="onboarding-heading" className="gary-panel-title">
                  Welcome to {snapshot.project_name}
                </h2>
                <span className="gary-badge gary-badge--info">0 tasks</span>
              </div>
              <p className="gary-panel-subtitle">
                No tasks are planned yet. Shape your architecture with{" "}
                <code className="gary-code-inline">gary-brainstorm</code>, then
                launch a <code className="gary-code-inline">gary-mastermind</code>{" "}
                session to plan waves, locks, and worker prompts.
              </p>
            </div>

            {snapshot.blueprint_path ? (
              <button
                type="button"
                className="gary-badge gary-badge--live"
                style={{ cursor: onNavigateTab ? "pointer" : "default" }}
                onClick={onNavigateTab ? () => onNavigateTab("plan") : undefined}
                title="View blueprint in Plan tab"
              >
                <BookOpenIcon size={13} />
                <span>Blueprint ready: {snapshot.blueprint_path}</span>
              </button>
            ) : (
              <span className="gary-badge gary-badge--warn">
                <BookOpenIcon size={13} />
                <span>No blueprint yet (docs/BLUEPRINT.md)</span>
              </span>
            )}
          </div>

          <div
            style={{
              display: "flex",
              alignItems: "center",
              gap: 8,
              flexWrap: "wrap",
            }}
          >
            <button
              type="button"
              className="gary-btn gary-btn--secondary"
              onClick={() => void handleCopyOnboardingPrompt("brainstorm")}
            >
              {copiedPrompt === "brainstorm" ? <CheckIcon /> : <CopyIcon />}
              <span>
                {copiedPrompt === "brainstorm"
                  ? "Copied gary-brainstorm Prompt"
                  : "Copy gary-brainstorm Prompt"}
              </span>
            </button>

            <button
              type="button"
              className="gary-btn gary-btn--primary"
              onClick={() => void handleCopyOnboardingPrompt("mastermind")}
            >
              {copiedPrompt === "mastermind" ? <CheckIcon /> : <CopyIcon />}
              <span>
                {copiedPrompt === "mastermind"
                  ? "Copied gary-mastermind Prompt"
                  : "Copy gary-mastermind Prompt"}
              </span>
            </button>
          </div>
        </section>
      ) : null}

      {/* Live ATC Topology Strip */}
      <section
        className="gary-atc-strip"
        aria-label="Air Traffic Control topology"
      >
        <div className="gary-atc-node gary-atc-node--tower">
          <div className="gary-atc-node-head">
            <span className="gary-atc-kicker">TOWER</span>
            <span
              className={`gary-status-dot ${
                liveMasterminds.length > 0
                  ? "gary-status-dot--live"
                  : "gary-status-dot--idle"
              }`}
              aria-hidden="true"
            />
          </div>
          <div className="gary-atc-node-metric">
            {liveMasterminds.length > 0
              ? liveMasterminds[0].model ?? liveMasterminds[0].client_name
              : "No live Mastermind"}
          </div>
          <div className="gary-atc-node-sub">
            Mode: {doc.dispatch_mode || "parallel"} · Rev #{doc.revision}
          </div>
        </div>

        <div className="gary-atc-arrow" aria-hidden="true">
          <ArrowRightIcon />
        </div>

        <div
          className="gary-atc-node gary-atc-node--workers"
          onClick={onNavigateTab ? () => onNavigateTab("board") : undefined}
        >
          <div className="gary-atc-node-head">
            <span className="gary-atc-kicker">WORKERS</span>
            <span className="gary-atc-count-badge">
              {liveWorkers.length} live · {busyWorkers.length} busy
            </span>
          </div>
          <div className="gary-atc-node-metric">
            {inProgressCount} in progress · {readyCount} ready
          </div>
          <div className="gary-atc-node-sub">
            {snapshot.locks.length} active lock
            {snapshot.locks.length === 1 ? "" : "s"} · max{" "}
            {snapshot.workflow_config.max_parallel_workers} parallel
          </div>
        </div>

        <div className="gary-atc-arrow" aria-hidden="true">
          <ArrowRightIcon />
        </div>

        <div
          className={`gary-atc-node gary-atc-node--gate ${
            reviewCount > 0 ? "gary-atc-node--attention" : ""
          }`}
          onClick={onNavigateTab ? () => onNavigateTab("gate") : undefined}
        >
          <div className="gary-atc-node-head">
            <span className="gary-atc-kicker">GATE</span>
            <span className="gary-atc-count-badge">{reviewCount} waiting</span>
          </div>
          <div className="gary-atc-node-metric">
            {doneCount} shipped · {collisionCount} collision
            {collisionCount === 1 ? "" : "s"}
          </div>
          <div className="gary-atc-node-sub">
            Policy: {snapshot.workflow_config.merge_policy}
          </div>
        </div>
      </section>

      <div className="gary-pulse-grid">
        {/* Left column: Live Agent Sessions */}
        <section
          className="gary-panel gary-pulse-sessions"
          aria-labelledby="pulse-sessions-heading"
        >
          <div className="gary-panel-header">
            <div>
              <h2 id="pulse-sessions-heading" className="gary-panel-title">
                Live Agent Fleet
              </h2>
              <p className="gary-panel-subtitle">
                {aliveSessions.length} active of {snapshot.sessions.length}{" "}
                recorded session{snapshot.sessions.length === 1 ? "" : "s"}
              </p>
            </div>

            {snapshot.sessions.length > aliveSessions.length ? (
              <button
                type="button"
                className="gary-btn gary-btn--ghost"
                onClick={() => setShowAllSessions((prev) => !prev)}
              >
                {showAllSessions ? "Active Only" : "Show All"}
              </button>
            ) : null}
          </div>

          {sortedSessions.length === 0 ? (
            <div className="gary-empty-state">
              No agent sessions registered yet. Start a Mastermind or Worker via
              MCP to see live telemetry here.
            </div>
          ) : (
            <div className="gary-session-list">
              {sortedSessions.map((session) => {
                const task = session.current_task_id
                  ? taskMap.get(session.current_task_id)
                  : undefined;
                const dirtyTouches = getDirtyTouches(session, task, snapshot);

                return (
                  <article
                    key={session.session_id}
                    className={`gary-session-card ${
                      session.is_alive
                        ? "gary-session-card--alive"
                        : "gary-session-card--stale"
                    }`}
                  >
                    <div className="gary-session-card-top">
                      <div className="gary-session-identity">
                        <span
                          className={`gary-role-badge gary-role-badge--${session.role}`}
                        >
                          {session.role}
                        </span>
                        <span className="gary-session-client">
                          {session.client_name}
                          {session.client_version &&
                          session.client_version !== "0"
                            ? ` v${session.client_version}`
                            : ""}
                        </span>
                        <span className="gary-session-model">
                          {session.model ?? "unknown model"}
                        </span>
                      </div>

                      <div className="gary-session-health">
                        <span
                          className={`gary-status-dot ${
                            session.is_alive
                              ? "gary-status-dot--live"
                              : "gary-status-dot--idle"
                          }`}
                          aria-hidden="true"
                        />
                        <span className="gary-session-status-text">
                          {session.status}
                        </span>
                        <span className="gary-session-alive-tag">
                          {session.is_alive ? "Alive" : "Offline"}
                        </span>
                      </div>
                    </div>

                    <div className="gary-session-meta">
                      <span>PID {session.pid}</span>
                      <span>
                        Heartbeat:{" "}
                        {formatRelativeTime(
                          session.last_seen,
                          snapshot.generated_at,
                        )}
                      </span>
                      <span title={session.session_id}>
                        ID {session.session_id.slice(0, 8)}
                      </span>
                    </div>

                    <div className="gary-session-task-row">
                      <span className="gary-session-field-label">Task:</span>
                      {session.current_task_id ? (
                        onInspectTask ? (
                          <button
                            type="button"
                            className="gary-session-task-pill"
                            style={{
                              cursor: "pointer",
                              font: "inherit",
                              color: "inherit",
                              textAlign: "left",
                            }}
                            title={`Inspect ${session.current_task_id} in ${
                              task?.status === "review" ? "Gate" : "Board"
                            }`}
                            onClick={() =>
                              onInspectTask(
                                session.current_task_id!,
                                task?.status === "review" ? "gate" : "board",
                              )
                            }
                          >
                            <strong>{session.current_task_id}</strong>
                            {task ? ` — ${task.title}` : ""}
                          </button>
                        ) : (
                          <span className="gary-session-task-pill">
                            <strong>{session.current_task_id}</strong>
                            {task ? ` — ${task.title}` : ""}
                          </span>
                        )
                      ) : (
                        <span className="gary-muted">Unassigned</span>
                      )}
                    </div>

                    <div className="gary-session-touches">
                      <span className="gary-session-field-label">
                        Dirty touches:
                      </span>
                      {dirtyTouches.length > 0 ? (
                        <ul className="gary-touch-list">
                          {dirtyTouches.map((touch) => (
                            <li key={touch.label}>
                              {onInspectFile ? (
                                <button
                                  type="button"
                                  className="gary-touch-chip"
                                  style={{ cursor: "pointer" }}
                                  title={`Inspect ${touch.filePath} in Radar`}
                                  onClick={() => onInspectFile(touch.filePath)}
                                >
                                  {touch.label}
                                </button>
                              ) : (
                                <span className="gary-touch-chip">{touch.label}</span>
                              )}
                            </li>
                          ))}
                        </ul>
                      ) : (
                        <span className="gary-muted">None</span>
                      )}
                    </div>
                  </article>
                );
              })}
            </div>
          )}
        </section>

        {/* Right column: Gary Pet & Mastermind Continuity */}
        <div className="gary-pulse-aside">
          <GaryPet
            pet={snapshot.pet}
            activeWorkersCount={busyWorkers.length}
            liveWorkersCount={liveWorkers.length}
            inReviewCount={reviewCount}
            onFeed={onFeedGary}
            onPat={onPatGary}
            onCycleHat={onCycleGaryHat}
          />

          <section
            className="gary-panel gary-continuity-panel"
            aria-labelledby="continuity-heading"
          >
            <div className="gary-panel-header">
              <div>
                <h2 id="continuity-heading" className="gary-panel-title">
                  Mastermind Continuity
                </h2>
                <p className="gary-panel-subtitle">
                  Revision #{doc.revision}
                  {doc.updated_by_model ? ` · ${doc.updated_by_model}` : ""}
                </p>
              </div>
              <span className="gary-mode-badge">
                {doc.dispatch_mode || "parallel"}
              </span>
            </div>

            <div className="gary-continuity-body">
              <div className="gary-continuity-field">
                <span className="gary-continuity-label">Current Phase</span>
                <p className="gary-continuity-value">
                  {doc.current_phase || "Not yet set by Mastermind"}
                </p>
              </div>

              {doc.project_goal ? (
                <div className="gary-continuity-field">
                  <span className="gary-continuity-label">Project Goal</span>
                  <p className="gary-continuity-value">{doc.project_goal}</p>
                </div>
              ) : null}

              <div className="gary-continuity-field">
                <span className="gary-continuity-label">Next Steps</span>
                {doc.next_steps.length > 0 ? (
                  <ul className="gary-continuity-list">
                    {doc.next_steps.map((step, idx) => (
                      <li key={`${idx}-${step}`}>{step}</li>
                    ))}
                  </ul>
                ) : (
                  <p className="gary-muted">No next steps recorded.</p>
                )}
              </div>

              <div className="gary-continuity-field">
                <span className="gary-continuity-label">
                  Recent Continuity Log ({snapshot.mastermind_log.length})
                </span>
                {recentLog.length > 0 ? (
                  <ul className="gary-log-list">
                    {recentLog.map((entry) => (
                      <li key={entry.entry_id} className="gary-log-item">
                        <div className="gary-log-item-head">
                          <span className="gary-log-kind">{entry.event_kind}</span>
                          <span className="gary-log-model">
                            {entry.model ?? "system"}
                          </span>
                          <span className="gary-log-rev">
                            r{entry.doc_revision}
                          </span>
                          <span className="gary-log-time">
                            {formatRelativeTime(
                              entry.created_at,
                              snapshot.generated_at,
                            )}
                          </span>
                        </div>
                        <p className="gary-log-summary">{entry.summary}</p>
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p className="gary-muted">No Mastermind handoff events yet.</p>
                )}
              </div>
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
