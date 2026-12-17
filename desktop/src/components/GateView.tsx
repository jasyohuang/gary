import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { DesktopSnapshot, DiffPayloadDto, TaskDto } from "../types/gary";
import { DiffViewer } from "./DiffViewer";

export interface GateViewProps {
  snapshot: DesktopSnapshot;
  onFetchDiff: (taskId: string) => Promise<DiffPayloadDto>;
  onApproveTask: (taskId: string, notes?: string | null) => Promise<void>;
  onRejectTask: (taskId: string, notes: string) => Promise<void>;
  onRethinkTask: (taskId: string, note: string) => Promise<void>;
  focusedTaskId?: string | null;
  onClearFocusedTask?: () => void;
  onNotify?: (message: string) => void;
}

type GateModalAction = "approve" | "reject" | "rethink";

export function GateView({
  snapshot,
  onFetchDiff,
  onApproveTask,
  onRejectTask,
  onRethinkTask,
  focusedTaskId,
  onClearFocusedTask,
  onNotify,
}: GateViewProps) {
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

  const openModal = (action: GateModalAction) => {
    setModalAction(action);
    setModalNotes("");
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

    setModalSubmitting(true);
    setModalError(null);
    try {
      if (modalAction === "approve") {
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
    <section className="gary-view gary-gate-view" aria-label="Gate Review Queue">
      <header className="gary-view-toolbar gary-gate-toolbar">
        <div className="gary-gate-toolbar__left">
          <h2 className="gary-view-title">Gate Review</h2>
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
              {diffLoading ? "Refreshing..." : "Refresh Diff"}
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
              className="gary-btn gary-btn--success"
              onClick={() => openModal("approve")}
            >
              Approve &amp; Merge
            </button>
          </div>
        )}
      </header>

      <div className="gary-gate-layout">
        <aside className="gary-gate-queue" aria-label="Review queue list">
          <div className="gary-gate-queue__header">
            <h3>Review Queue</h3>
            <span className="gary-count-badge">{reviewTasks.length}</span>
          </div>

          {reviewTasks.length === 0 ? (
            <div className="gary-empty-state">
              No tasks are currently in review. Submitted worker branches appear here.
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
                        <span className="gary-badge gary-badge--wave">
                          W{task.wave}
                        </span>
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
              All clear — no submissions pending Gate review.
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
                    <strong>Acceptance Criteria:</strong>{" "}
                    <span>{selectedTask.acceptance_criteria || "—"}</span>
                  </div>
                  {latestAttempt && (
                    <div>
                      <strong>Latest Submission:</strong>{" "}
                      <span>
                        #{latestAttempt.attempt_id} ({latestAttempt.model ?? "worker"}):{" "}
                        {latestAttempt.summary}
                      </span>
                    </div>
                  )}
                </div>
              </div>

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
            className={`gary-modal gary-gate-modal gary-gate-modal--${modalAction}`}
            role="dialog"
            aria-modal="true"
            aria-labelledby="gary-gate-modal-title"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="gary-modal__header">
              <h3 id="gary-gate-modal-title">
                {modalAction === "approve"
                  ? `Approve & Merge ${selectedTask.task_id}`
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
                  The task will return to the worker queue with your guidance notes stored
                  in the forensic attempts ledger.
                </p>
              )}

              {modalAction === "rethink" && (
                <p className="gary-modal__hint">
                  The task will be flagged for replanning and your note will be recorded
                  in the attempts history.
                </p>
              )}

              <label className="gary-field">
                <span className="gary-field__label">
                  {modalAction === "approve"
                    ? "Merge / Review Notes (optional)"
                    : modalAction === "reject"
                      ? "Rejection & Guidance Notes (required)"
                      : "Rethink Note (required)"}
                </span>
                <textarea
                  className="gary-textarea"
                  rows={4}
                  placeholder={
                    modalAction === "approve"
                      ? "Optional review note..."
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
                    modalAction === "approve"
                      ? "gary-btn--success"
                      : modalAction === "reject"
                        ? "gary-btn--danger"
                        : "gary-btn--warn"
                  }`}
                  disabled={modalSubmitting}
                >
                  {modalSubmitting
                    ? "Processing..."
                    : modalAction === "approve"
                      ? "Confirm Approve & Merge"
                      : modalAction === "reject"
                        ? "Confirm Reject"
                        : "Confirm Rethink"}
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </section>
  );
}

export default GateView;
