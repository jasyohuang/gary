import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { isIgnored, isSerious, isStrict, sendBackNote } from "../lib/security";
import { plural } from "../lib/tasks";
import type {
  AcceptRiskDto,
  DesktopSnapshot,
  DiffPayloadDto,
  SecurityFindingDto,
  TaskDto,
} from "../types/gary";
import { DiffViewer } from "./DiffViewer";
import { FindingCard, IgnoreFindingDialog } from "./Findings";

export interface ReviewViewProps {
  snapshot: DesktopSnapshot;
  onFetchDiff: (taskId: string) => Promise<DiffPayloadDto>;
  onApproveTask: (
    taskId: string,
    notes?: string | null,
    acceptRisk?: AcceptRiskDto | null,
  ) => Promise<void>;
  onRejectTask: (taskId: string, notes: string) => Promise<void>;
  onRethinkTask: (taskId: string, note: string) => Promise<void>;
  onIgnoreFinding: (findingId: string, reason: string) => Promise<void>;
  onStopIgnoring: (findingId: string) => Promise<void>;
  focusedTaskId?: string | null;
  onClearFocusedTask?: () => void;
  onNotify?: (message: string) => void;
}

type GateModalAction = "approve" | "reject" | "rethink";

export function ReviewView({
  snapshot,
  onFetchDiff,
  onApproveTask,
  onRejectTask,
  onRethinkTask,
  onIgnoreFinding,
  onStopIgnoring,
  focusedTaskId,
  onClearFocusedTask,
  onNotify,
}: ReviewViewProps) {
  const reviewTasks = useMemo(() => {
    return snapshot.tasks
      .filter((t) => t.status === "review")
      .sort((a, b) => {
        if (b.priority !== a.priority) return b.priority - a.priority;
        return b.updated_at - a.updated_at;
      });
  }, [snapshot.tasks]);

  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [diff, setDiff] = useState<DiffPayloadDto | null>(null);
  const [diffLoading, setDiffLoading] = useState(false);
  const [diffError, setDiffError] = useState<string | null>(null);
  const [viewMode, setViewMode] = useState<"unified" | "split">("split");

  // Modal state
  const [modalAction, setModalAction] = useState<GateModalAction | null>(null);
  const [modalNotes, setModalNotes] = useState("");
  const [modalSubmitting, setModalSubmitting] = useState(false);
  const [modalError, setModalError] = useState<string | null>(null);

  const [ignoring, setIgnoring] = useState<SecurityFindingDto | null>(null);

  const fetchSeqRef = useRef(0);
  const lastHandledFocusRef = useRef<string | null>(null);

  // Deep-link focus to a specific review task
  useEffect(() => {
    if (!focusedTaskId) {
      lastHandledFocusRef.current = null;
      return;
    }
    if (lastHandledFocusRef.current === focusedTaskId) return;
    if (reviewTasks.some((t) => t.task_id === focusedTaskId)) {
      lastHandledFocusRef.current = focusedTaskId;
      setSelectedTaskId(focusedTaskId);
      onClearFocusedTask?.();
    }
  }, [focusedTaskId, reviewTasks, onClearFocusedTask]);

  // Keep selection aligned with current review queue
  useEffect(() => {
    if (reviewTasks.length === 0) {
      setSelectedTaskId(null);
      setDiff(null);
      setDiffError(null);
      return;
    }
    if (focusedTaskId && reviewTasks.some((t) => t.task_id === focusedTaskId)) {
      return;
    }
    if (!selectedTaskId || !reviewTasks.some((t) => t.task_id === selectedTaskId)) {
      setSelectedTaskId(reviewTasks[0].task_id);
    }
  }, [reviewTasks, selectedTaskId, focusedTaskId]);

  const selectedTask = useMemo<TaskDto | null>(
    () => reviewTasks.find((t) => t.task_id === selectedTaskId) ?? null,
    [reviewTasks, selectedTaskId],
  );

  const findings = selectedTask
    ? (snapshot.security.task_findings[selectedTask.task_id] ?? [])
    : [];
  const openFindings = findings.filter((f) => !isIgnored(f));
  const serious = findings.filter(isSerious);
  const mustOverride = serious.length > 0 && isStrict(snapshot);
  const aiReviewed =
    selectedTask !== null && snapshot.security.reviewed_tasks.includes(selectedTask.task_id);

  const loadDiffForTask = useCallback(
    async (taskId: string) => {
      const seq = ++fetchSeqRef.current;
      setDiffLoading(true);
      setDiffError(null);
      try {
        const payload = await onFetchDiff(taskId);
        if (fetchSeqRef.current === seq) {
          setDiff(payload);
        }
      } catch (err) {
        if (fetchSeqRef.current === seq) {
          setDiff(null);
          setDiffError(
            err instanceof Error ? err.message : `Failed to load diff for ${taskId}.`,
          );
        }
      } finally {
        if (fetchSeqRef.current === seq) {
          setDiffLoading(false);
        }
      }
    },
    [onFetchDiff],
  );

  useEffect(() => {
    if (!selectedTaskId) return;
    void loadDiffForTask(selectedTaskId);
  }, [selectedTaskId, loadDiffForTask]);

  // Escape key closes open modal when idle
  useEffect(() => {
    if (!modalAction) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !modalSubmitting) {
        setModalAction(null);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [modalAction, modalSubmitting]);

  const openModal = (action: GateModalAction, notes = "") => {
    setModalAction(action);
    setModalNotes(notes);
    setModalError(null);
  };

  const closeModal = () => {
    if (modalSubmitting) return;
    setModalAction(null);
    setModalError(null);
  };

  const handleConfirmModal = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedTask || !modalAction) return;
    const trimmed = modalNotes.trim();

    if ((modalAction === "reject" || modalAction === "rethink") && !trimmed) {
      setModalError(
        modalAction === "reject"
          ? "Guidance notes are required when rejecting a submission."
          : "A rethink note is required explaining what should change.",
      );
      return;
    }

    if (modalAction === "approve" && mustOverride && !trimmed) {
      setModalError("Say why this can be merged with these problems open.");
      return;
    }

    setModalSubmitting(true);
    setModalError(null);
    try {
      if (modalAction === "approve" && mustOverride) {
        await onApproveTask(selectedTask.task_id, null, {
          reason: trimmed,
          finding_ids: serious.map((f) => f.finding_id),
        });
        onNotify?.(`Merged ${selectedTask.task_id} with ${plural(serious.length, "problem")} open`);
      } else if (modalAction === "approve") {
        await onApproveTask(selectedTask.task_id, trimmed || null);
        onNotify?.(`Approved & merged ${selectedTask.task_id}`);
      } else if (modalAction === "reject") {
        await onRejectTask(selectedTask.task_id, trimmed);
        onNotify?.(`Rejected ${selectedTask.task_id} with guidance notes`);
      } else {
        await onRethinkTask(selectedTask.task_id, trimmed);
        onNotify?.(`Sent ${selectedTask.task_id} back for rethink`);
      }
      setModalAction(null);
      setModalNotes("");
    } catch (err) {
      setModalError(err instanceof Error ? err.message : "Gate action failed.");
    } finally {
      setModalSubmitting(false);
    }
  };

  const latestAttempt =
    selectedTask && selectedTask.attempts.length > 0
      ? selectedTask.attempts[selectedTask.attempts.length - 1]
      : null;

  return (
    <section className="gary-view gary-gate-view" aria-label="Review">
      <header className="gary-view-toolbar gary-gate-toolbar">
        <div className="gary-gate-toolbar__left">
          <h2 className="gary-view-title">Review</h2>
          <span className="gary-stat-pill gary-stat-pill--review">
            {reviewTasks.length} awaiting review
          </span>
        </div>

        {selectedTask && (
          <div className="gary-gate-toolbar__actions">
            <button
              type="button"
              className="gary-btn gary-btn--ghost"
              onClick={() => void loadDiffForTask(selectedTask.task_id)}
              disabled={diffLoading}
            >
              {diffLoading ? "Refreshing..." : "Refresh"}
            </button>
            <button
              type="button"
              className="gary-btn gary-btn--warn"
              onClick={() => openModal("rethink")}
            >
              Rethink
            </button>
            <button
              type="button"
              className="gary-btn gary-btn--danger"
              onClick={() => openModal("reject")}
            >
              Reject with Notes
            </button>
            <button
              type="button"
              className={`gary-btn ${mustOverride ? "gary-btn--ghost" : "gary-btn--success"}`}
              onClick={() => openModal("approve")}
            >
              {mustOverride ? "Merge anyway…" : "Approve & Merge"}
            </button>
          </div>
        )}
      </header>

      <div className="gary-gate-layout">
        <aside className="gary-gate-queue" aria-label="Review queue list">
          <div className="gary-gate-queue__header">
            <h3>Waiting for you</h3>
            <span className="gary-count-badge">{reviewTasks.length}</span>
          </div>

          {reviewTasks.length === 0 ? (
            <div className="gary-empty-state">
              Finished tasks appear here.
            </div>
          ) : (
            <ul className="gary-gate-queue__list">
              {reviewTasks.map((task) => {
                const isSelected = task.task_id === selectedTask?.task_id;
                const lastAttempt =
                  task.attempts.length > 0
                    ? task.attempts[task.attempts.length - 1]
                    : null;

                return (
                  <li key={task.task_id}>
                    <button
                      type="button"
                      className={`gary-gate-queue-item${
                        isSelected ? " gary-gate-queue-item--selected" : ""
                      }`}
                      data-selected={isSelected ? "true" : "false"}
                      onClick={() => setSelectedTaskId(task.task_id)}
                    >
                      <div className="gary-gate-queue-item__top">
                        <span className="gary-task-id">{task.task_id}</span>
                        {(snapshot.security.task_findings[task.task_id] ?? []).some(isSerious) ? (
                          <span className="gary-badge gary-badge--red">Security</span>
                        ) : null}
                      </div>
                      <div className="gary-gate-queue-item__title">{task.title}</div>
                      {task.branch_name && (
                        <code className="gary-gate-queue-item__branch">
                          {task.branch_name}
                        </code>
                      )}
                      {lastAttempt?.summary && (
                        <p className="gary-gate-queue-item__summary">
                          {lastAttempt.summary}
                        </p>
                      )}
                    </button>
                  </li>
                );
              })}
            </ul>
          )}
        </aside>

        <div className="gary-gate-main">
          {!selectedTask ? (
            <div className="gary-empty-state">
              All clear. There is nothing to review.
            </div>
          ) : (
            <>
              <div className="gary-gate-task-summary">
                <div className="gary-gate-task-summary__head">
                  <div>
                    <span className="gary-task-id">{selectedTask.task_id}</span>
                    <h3 className="gary-gate-task-summary__title">
                      {selectedTask.title}
                    </h3>
                  </div>
                  <div className="gary-chip-list">
                    {selectedTask.modules.map((mod) => (
                      <span key={mod} className="gary-module-chip">
                        {mod}
                      </span>
                    ))}
                  </div>
                </div>

                <div className="gary-gate-task-summary__details">
                  <div>
                    <strong>Done when:</strong>{" "}
                    <span>{selectedTask.acceptance_criteria || "—"}</span>
                  </div>
                  {latestAttempt && (
                    <div>
                      <strong>Agent's notes:</strong>{" "}
                      <span>
                        {latestAttempt.summary}
                        {latestAttempt.model ? ` (${latestAttempt.model})` : ""}
                      </span>
                    </div>
                  )}
                </div>
              </div>

              <section className="gary-gate-security" aria-label="Security">
                <div className="gary-gate-security__head">
                  <h3>
                    {serious.length > 0
                      ? plural(serious.length, "serious security problem")
                      : openFindings.length > 0
                        ? plural(openFindings.length, "smaller security problem")
                        : "No open security problems found in this change"}
                  </h3>
                  <span className="gary-muted">
                    {aiReviewed ? "Also reviewed by AI" : "Not reviewed by AI for security yet"}
                  </span>
                  {openFindings.length > 0 ? (
                    <button
                      type="button"
                      className="gary-btn gary-btn--secondary gary-btn--sm"
                      onClick={() => openModal("reject", sendBackNote(openFindings))}
                    >
                      Send back to fix
                    </button>
                  ) : null}
                </div>
                {findings.length > 0 ? (
                  <ul className="gary-finding-list">
                    {findings.map((f) => (
                      <FindingCard
                        key={f.finding_id}
                        finding={f}
                        onIgnore={() => setIgnoring(f)}
                        onStopIgnoring={() =>
                          void onStopIgnoring(f.finding_id).catch(() => undefined)
                        }
                      />
                    ))}
                  </ul>
                ) : null}
              </section>

              {diffError && (
                <div className="gary-alert gary-alert--red">{diffError}</div>
              )}

              <DiffViewer
                diff={diff}
                loading={diffLoading}
                viewMode={viewMode}
                onViewModeChange={setViewMode}
              />
            </>
          )}
        </div>
      </div>

      {modalAction && selectedTask && (
        <div
          className="gary-modal-backdrop"
          role="presentation"
          onClick={closeModal}
        >
          <div
            className={`gary-modal gary-gate-modal gary-gate-modal--${
              modalAction === "approve" && mustOverride ? "reject" : modalAction
            }`}
            role="dialog"
            aria-modal="true"
            aria-labelledby="gary-gate-modal-title"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="gary-modal__header">
              <h3 id="gary-gate-modal-title">
                {modalAction === "approve"
                  ? `${mustOverride ? "Merge anyway:" : "Approve & Merge"} ${selectedTask.task_id}`
                  : modalAction === "reject"
                    ? `Reject ${selectedTask.task_id} with Guidance`
                    : `Rethink ${selectedTask.task_id}`}
              </h3>
              <button
                type="button"
                className="gary-btn gary-btn--icon"
                onClick={closeModal}
                disabled={modalSubmitting}
                aria-label="Close modal"
              >
                ×
              </button>
            </div>

            <form className="gary-modal__body" onSubmit={handleConfirmModal}>
              <p className="gary-modal__subtitle">
                <strong>{selectedTask.title}</strong>
                {selectedTask.branch_name && (
                  <>
                    {" "}
                    · Branch <code className="gary-code-inline">{selectedTask.branch_name}</code>
                  </>
                )}
              </p>

              {modalAction === "approve" && (
                <>
                  {serious.length > 0 && (
                    <div className="gary-alert gary-alert--red">
                      {plural(serious.length, "serious security problem")} still open:
                      <ul className="gary-gate-open">
                        {serious.map((f) => (
                          <li key={f.finding_id}>{f.title}</li>
                        ))}
                      </ul>
                    </div>
                  )}
                  {diff && (
                    <div className="gary-modal-diff-recap">
                      <span>
                        Merging into{" "}
                        <code className="gary-code-inline">{diff.base_branch}</code>:{" "}
                        {diff.files_changed} file(s), +{diff.insertions} / -
                        {diff.deletions}
                      </span>
                    </div>
                  )}
                  {diff && diff.lock_violations.length > 0 && (
                    <div className="gary-alert gary-alert--red">
                      Warning: this diff touches {diff.lock_violations.length} locked
                      module(s): {diff.lock_violations.join(", ")}. Verify before merging.
                    </div>
                  )}
                </>
              )}

              {modalAction === "reject" && (
                <p className="gary-modal__hint">
                  The task goes back to “Ready to start” and the next agent gets your notes.
                  Its work so far is kept.
                </p>
              )}

              {modalAction === "rethink" && (
                <p className="gary-modal__hint">
                  Use this when the approach itself is wrong. The task starts over, and the next
                  agent is told not to repeat it.
                </p>
              )}

              <label className="gary-field">
                <span className="gary-field__label">
                  {modalAction === "approve"
                    ? mustOverride
                      ? "Why is it fine to merge this? (required)"
                      : "Merge / Review Notes (optional)"
                    : modalAction === "reject"
                      ? "Rejection & Guidance Notes (required)"
                      : "Rethink Note (required)"}
                </span>
                <textarea
                  className="gary-textarea"
                  rows={4}
                  placeholder={
                    modalAction === "approve"
                      ? mustOverride
                        ? "Your reason is kept with the task..."
                        : "Optional review note..."
                      : modalAction === "reject"
                        ? "Explain what failed verification and exact steps to fix..."
                        : "Explain why the task spec or decomposition needs a rethink..."
                  }
                  value={modalNotes}
                  onChange={(e) => setModalNotes(e.target.value)}
                  disabled={modalSubmitting}
                  autoFocus
                />
              </label>

              {modalError && (
                <div className="gary-alert gary-alert--red">{modalError}</div>
              )}

              <div className="gary-modal__footer">
                <button
                  type="button"
                  className="gary-btn gary-btn--ghost"
                  onClick={closeModal}
                  disabled={modalSubmitting}
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  className={`gary-btn ${
                    modalAction === "approve" && !mustOverride
                      ? "gary-btn--success"
                      : modalAction !== "rethink"
                        ? "gary-btn--danger"
                        : "gary-btn--warn"
                  }`}
                  disabled={modalSubmitting}
                >
                  {modalSubmitting
                    ? "Processing..."
                    : modalAction === "approve"
                      ? mustOverride
                        ? "Merge anyway"
                        : "Confirm Approve & Merge"
                      : modalAction === "reject"
                        ? "Confirm Reject"
                        : "Confirm Rethink"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}

      {ignoring ? (
        <IgnoreFindingDialog
          finding={ignoring}
          onConfirm={(reason) => onIgnoreFinding(ignoring.finding_id, reason)}
          onClose={() => setIgnoring(null)}
        />
      ) : null}
    </section>
  );
}

export default ReviewView;
