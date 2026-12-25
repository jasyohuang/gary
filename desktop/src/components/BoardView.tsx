import React, {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type {
  DesktopSnapshot,
  LockDto,
  SessionDto,
  StarterPromptDto,
  TaskDto,
  WaveDto,
} from "../types/gary";
import { copyTextToClipboard } from "../lib/clipboard";
import {
  buildTaskMap,
  plural,
  STAGE_LABELS,
  taskStage,
  waitingReason,
  type TaskStage,
} from "../lib/tasks";

export interface BoardViewProps {
  snapshot: DesktopSnapshot;
  mode: BoardMode;
  /** Layout buttons shared with the plan, shown next to the title. */
  switcher?: React.ReactNode;
  onInspectTask?: (taskId: string, preferredTab?: "tasks" | "review") => void;
  onFetchStarterPrompt?: (taskId: string) => Promise<StarterPromptDto>;
  onRethinkTask: (taskId: string, note: string) => Promise<void>;
  focusedTaskId?: string | null;
  onClearFocusedTask?: () => void;
  onNotify?: (message: string) => void;
}

type BoardMode = "kanban" | "dag";

interface DagEdge {
  id: string;
  fromId: string;
  toId: string;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  satisfied: boolean;
}

const KANBAN_COLUMNS: Array<{ id: TaskStage; description: string }> = [
  { id: "ready", description: "Hand one to an agent" },
  { id: "in_progress", description: "An agent is on it" },
  { id: "review", description: "Finished, check it" },
  { id: "blocked", description: "Can't start yet" },
  { id: "orphaned", description: "Needs your help" },
  { id: "done", description: "Merged" },
];

/** Older finished tasks stay behind a button so they don't bury current work. */
const DONE_PREVIEW = 6;

function formatTimestamp(ms: number): string {
  if (!ms) return "—";
  const normalized = ms < 1e12 ? ms * 1000 : ms;
  try {
    return new Date(normalized).toLocaleString();
  } catch {
    return String(ms);
  }
}

function buildFallbackStarterPrompt(
  task: TaskDto,
  snapshot: DesktopSnapshot,
  canStartNow: boolean,
): StarterPromptDto {
  const lines = [
    `# G.A.R.Y. Worker Starter Prompt — ${task.task_id}: ${task.title}`,
    "",
    `- Repository: ${snapshot.repo_root}`,
    `- Task ID: ${task.task_id}`,
    `- Wave: ${task.wave}`,
    `- Ready to Start: ${canStartNow ? "yes" : "no (blocked on dependencies)"}`,
    `- Depends On: ${task.depends_on.length > 0 ? task.depends_on.join(", ") : "none"}`,
    `- Owned Modules: ${task.modules.length > 0 ? task.modules.join(", ") : "none specified"}`,
    "",
    "## Bootstrap",
    `1. Call register_session(role="worker", model="<your-model>", repo_path="${snapshot.repo_root}")`,
    `2. Call claim_task(task_id="${task.task_id}", session_id="<session_id>")`,
    "3. Work exclusively inside the returned worktree_path.",
    "",
    "## Specification",
    task.spec || "(no spec provided)",
    "",
    "## Acceptance Criteria",
    task.acceptance_criteria || "(none specified)",
  ];

  if (task.attempts.length > 0) {
    lines.push("", "## Prior Attempts (Forensic Handoff)");
    for (const attempt of task.attempts) {
      lines.push(`- Attempt #${attempt.attempt_id} (${attempt.outcome}): ${attempt.summary}`);
      if (attempt.rejected_approach) {
        lines.push(`  Rejected Approach: ${attempt.rejected_approach}`);
      }
      if (attempt.error_log) {
        lines.push(`  Error Log: ${attempt.error_log}`);
      }
    }
  }

  return {
    task_id: task.task_id,
    title: task.title,
    wave: task.wave,
    execution_mode: "parallel",
    can_start_now: canStartNow,
    depends_on: task.depends_on,
    prompt_text: lines.join("\n"),
  };
}

export function BoardView({
  snapshot,
  mode,
  switcher,
  onInspectTask,
  onFetchStarterPrompt,
  onRethinkTask,
  focusedTaskId,
  onClearFocusedTask,
  onNotify,
}: BoardViewProps) {
  const [showAllDone, setShowAllDone] = useState(false);
  const [searchQuery, setSearchQuery] = useState("");
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [hoveredTaskId, setHoveredTaskId] = useState<string | null>(null);

  // Starter prompt state
  const [starterLoadingId, setStarterLoadingId] = useState<string | null>(null);
  const [starterPrompt, setStarterPrompt] = useState<StarterPromptDto | null>(null);
  const [starterError, setStarterError] = useState<string | null>(null);
  const [copiedTaskId, setCopiedTaskId] = useState<string | null>(null);

  // Rethink confirmation state
  const [rethinkOpen, setRethinkOpen] = useState(false);
  const [rethinkNote, setRethinkNote] = useState("");
  const [rethinkSubmitting, setRethinkSubmitting] = useState(false);
  const [rethinkError, setRethinkError] = useState<string | null>(null);

  // DAG edge measurement refs
  const dagContainerRef = useRef<HTMLDivElement | null>(null);
  const cardRefs = useRef<Map<string, HTMLDivElement>>(new Map());
  const [dagEdges, setDagEdges] = useState<DagEdge[]>([]);
  const [dagSize, setDagSize] = useState<{ width: number; height: number }>({
    width: 0,
    height: 0,
  });

  const taskMap = useMemo(() => buildTaskMap(snapshot.tasks), [snapshot.tasks]);

  const sessionMap = useMemo(() => {
    const map = new Map<string, SessionDto>();
    for (const s of snapshot.sessions) {
      map.set(s.session_id, s);
    }
    return map;
  }, [snapshot.sessions]);

  const lockByModule = useMemo(() => {
    const map = new Map<string, LockDto[]>();
    for (const lock of snapshot.locks) {
      const existing = map.get(lock.module_path) ?? [];
      existing.push(lock);
      map.set(lock.module_path, existing);
    }
    return map;
  }, [snapshot.locks]);

  const filteredTasks = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    if (!q) return snapshot.tasks;
    return snapshot.tasks.filter((task) => {
      return (
        task.task_id.toLowerCase().includes(q) ||
        task.title.toLowerCase().includes(q) ||
        task.spec.toLowerCase().includes(q) ||
        task.modules.some((m) => m.toLowerCase().includes(q))
      );
    });
  }, [snapshot.tasks, searchQuery]);

  const filteredTaskIds = useMemo(
    () => new Set(filteredTasks.map((t) => t.task_id)),
    [filteredTasks],
  );

  const groupedKanban = useMemo(() => {
    const columns: Record<TaskStage, TaskDto[]> = {
      ready: [],
      in_progress: [],
      review: [],
      blocked: [],
      orphaned: [],
      done: [],
    };
    const sorted = [...filteredTasks].sort((a, b) => b.priority - a.priority);
    for (const task of sorted) {
      columns[taskStage(task, taskMap)].push(task);
    }
    columns.done.sort((a, b) => b.updated_at - a.updated_at);
    return columns;
  }, [filteredTasks, taskMap]);

  const effectiveWaves = useMemo<WaveDto[]>(() => {
    if (snapshot.waves.length > 0) {
      return [...snapshot.waves].sort((a, b) => a.wave_number - b.wave_number);
    }
    // Derive wave buckets if backend waves array is empty
    const byWave = new Map<number, string[]>();
    for (const t of snapshot.tasks) {
      const w = t.wave || 1;
      const list = byWave.get(w) ?? [];
      list.push(t.task_id);
      byWave.set(w, list);
    }
    return Array.from(byWave.entries())
      .sort(([a], [b]) => a - b)
      .map(([waveNumber, taskIds]) => ({
        wave_number: waveNumber,
        mode: taskIds.length > 1 ? "parallel" : "serial",
        task_ids: taskIds,
        blocked_by_waves: waveNumber > 1 ? [waveNumber - 1] : [],
      }));
  }, [snapshot.waves, snapshot.tasks]);

  const selectedTask = useMemo(
    () => (selectedTaskId ? taskMap.get(selectedTaskId) ?? null : null),
    [selectedTaskId, taskMap],
  );

  const selectedWaiting = selectedTask ? waitingReason(selectedTask, taskMap) : null;

  const lastHandledFocusRef = useRef<string | null>(null);

  useEffect(() => {
    if (!focusedTaskId) {
      lastHandledFocusRef.current = null;
      return;
    }
    if (lastHandledFocusRef.current === focusedTaskId) return;
    const match = taskMap.get(focusedTaskId);
    if (!match) return;
    lastHandledFocusRef.current = focusedTaskId;
    setSelectedTaskId(match.task_id);
    if (!filteredTaskIds.has(match.task_id)) {
      setSearchQuery("");
    }
    onClearFocusedTask?.();
  }, [focusedTaskId, taskMap, filteredTaskIds, onClearFocusedTask]);

  useEffect(() => {
    // Reset inspector sub-states when switching inspected task
    setStarterPrompt(null);
    setStarterError(null);
    setRethinkOpen(false);
    setRethinkNote("");
    setRethinkError(null);
    // Opening the details narrows the board, which can push the card out of view.
    if (selectedTaskId) {
      document
        .querySelector(`.gary-task-card[data-task-id="${CSS.escape(selectedTaskId)}"]`)
        ?.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [selectedTaskId]);

  const setCardRef = useCallback(
    (taskId: string, el: HTMLDivElement | null) => {
      if (el) {
        cardRefs.current.set(taskId, el);
      } else {
        cardRefs.current.delete(taskId);
      }
    },
    [],
  );

  const measureDagEdges = useCallback(() => {
    if (mode !== "dag") {
      setDagEdges([]);
      return;
    }
    const container = dagContainerRef.current;
    if (!container) return;

    const containerRect = container.getBoundingClientRect();
    const scrollLeft = container.scrollLeft;
    const scrollTop = container.scrollTop;

    const nextEdges: DagEdge[] = [];
    for (const task of filteredTasks) {
      const toEl = cardRefs.current.get(task.task_id);
      if (!toEl) continue;
      const toRect = toEl.getBoundingClientRect();
      const x2 = toRect.left - containerRect.left + scrollLeft;
      const y2 = toRect.top - containerRect.top + scrollTop + toRect.height / 2;

      for (const depId of task.depends_on) {
        if (!filteredTaskIds.has(depId)) continue;
        const fromEl = cardRefs.current.get(depId);
        if (!fromEl) continue;
        const fromRect = fromEl.getBoundingClientRect();
        const x1 = fromRect.right - containerRect.left + scrollLeft;
        const y1 = fromRect.top - containerRect.top + scrollTop + fromRect.height / 2;
        const depTask = taskMap.get(depId);
        nextEdges.push({
          id: `${depId}->${task.task_id}`,
          fromId: depId,
          toId: task.task_id,
          x1,
          y1,
          x2,
          y2,
          satisfied: depTask?.status === "done",
        });
      }
    }

    setDagSize({
      width: Math.max(container.scrollWidth, container.clientWidth),
      height: Math.max(container.scrollHeight, container.clientHeight),
    });
    setDagEdges(nextEdges);
  }, [mode, filteredTasks, filteredTaskIds, taskMap]);

  useLayoutEffect(() => {
    measureDagEdges();
  }, [measureDagEdges, effectiveWaves]);

  useEffect(() => {
    if (mode !== "dag") return;
    const container = dagContainerRef.current;
    if (!container) return;

    const handleResize = () => measureDagEdges();
    window.addEventListener("resize", handleResize);

    let observer: ResizeObserver | null = null;
    if (typeof ResizeObserver !== "undefined") {
      observer = new ResizeObserver(() => measureDagEdges());
      observer.observe(container);
    }

    return () => {
      window.removeEventListener("resize", handleResize);
      observer?.disconnect();
    };
  }, [mode, measureDagEdges]);

  const handleCopyStarterPrompt = async (task: TaskDto) => {
    setStarterLoadingId(task.task_id);
    setStarterError(null);
    const canStartNow = taskStage(task, taskMap) === "ready";

    let dto: StarterPromptDto;
    try {
      if (onFetchStarterPrompt) {
        dto = await onFetchStarterPrompt(task.task_id);
      } else {
        dto = buildFallbackStarterPrompt(task, snapshot, canStartNow);
      }
      setStarterPrompt(dto);
      const copied = await copyTextToClipboard(dto.prompt_text);
      if (copied) {
        setCopiedTaskId(task.task_id);
        onNotify?.(`Copied starter prompt for ${task.task_id}`);
        window.setTimeout(() => {
          setCopiedTaskId((curr) => (curr === task.task_id ? null : curr));
        }, 2000);
      } else {
        setStarterError(
          "Clipboard access unavailable — prompt preview is shown below to copy manually.",
        );
      }
    } catch (err) {
      const fallback = buildFallbackStarterPrompt(task, snapshot, canStartNow);
      setStarterPrompt(fallback);
      const fallbackCopied = await copyTextToClipboard(fallback.prompt_text);
      if (fallbackCopied) {
        onNotify?.(`Copied starter prompt for ${task.task_id}`);
      }
      setStarterError(
        err instanceof Error
          ? `Fetched fallback prompt (${err.message})`
          : "Used fallback starter prompt.",
      );
    } finally {
      setStarterLoadingId(null);
    }
  };

  const handleConfirmRethink = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!selectedTask) return;
    const trimmed = rethinkNote.trim();
    if (!trimmed) {
      setRethinkError("Add a note so the next attempt goes differently.");
      return;
    }
    setRethinkSubmitting(true);
    setRethinkError(null);
    try {
      await onRethinkTask(selectedTask.task_id, trimmed);
      onNotify?.(`${selectedTask.task_id} will start over`);
      setRethinkOpen(false);
      setRethinkNote("");
    } catch (err) {
      setRethinkError(err instanceof Error ? err.message : "Could not start the task over.");
    } finally {
      setRethinkSubmitting(false);
    }
  };

  const renderTaskCard = (task: TaskDto, inDag = false) => {
    const column = taskStage(task, taskMap);
    const readyToLaunch = column === "ready";
    const waiting = waitingReason(task, taskMap);
    const session = task.assigned_session_id
      ? sessionMap.get(task.assigned_session_id)
      : undefined;
    const isSelected = selectedTaskId === task.task_id;
    const failedAttempts = task.attempts.filter(
      (a) => a.outcome === "failed" || a.outcome === "rejected" || a.error_log,
    ).length;

    return (
      <div
        key={task.task_id}
        ref={inDag ? (el) => setCardRef(task.task_id, el) : undefined}
        className={`gary-task-card gary-task-card--${column}${
          isSelected ? " gary-task-card--selected" : ""
        }${readyToLaunch ? " gary-task-card--launchable" : ""}`}
        data-task-id={task.task_id}
        data-status={column}
        data-selected={isSelected ? "true" : "false"}
        role="button"
        tabIndex={0}
        onClick={() => setSelectedTaskId(task.task_id)}
        onMouseEnter={() => setHoveredTaskId(task.task_id)}
        onMouseLeave={() =>
          setHoveredTaskId((curr) => (curr === task.task_id ? null : curr))
        }
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            setSelectedTaskId(task.task_id);
          }
        }}
      >
        <div className="gary-task-card__header">
          <span className="gary-task-id">{task.task_id}</span>
          <div className="gary-task-card__badges">
            {(task.complexity || task.recommended_model) && (
              <span
                className="gary-badge gary-badge--tier"
                title="Suggested difficulty and model"
              >
                {[task.complexity, task.recommended_model].filter(Boolean).join(" · ")}
              </span>
            )}
          </div>
        </div>

        <h4 className="gary-task-card__title">{task.title}</h4>
        {waiting && <p className="gary-task-card__waiting">{waiting}</p>}

        {task.modules.length > 0 && (
          <div className="gary-task-card__modules">
            {task.modules.slice(0, 3).map((mod) => (
              <span key={mod} className="gary-module-chip" title={mod}>
                {mod.split("/").slice(-2).join("/")}
              </span>
            ))}
            {task.modules.length > 3 && (
              <span className="gary-module-chip gary-module-chip--more">
                +{task.modules.length - 3}
              </span>
            )}
          </div>
        )}

        <div className="gary-task-card__footer">
          <div className="gary-task-card__meta">
            {session && (
              <span
                className={`gary-session-chip ${
                  session.is_alive ? "gary-session-chip--alive" : "gary-session-chip--dead"
                }`}
              >
                {session.model ?? session.client_name}
              </span>
            )}
            {(failedAttempts > 0 || task.attempts.length > 1) && (
              <span
                className={`gary-attempts-badge ${
                  failedAttempts > 0 ? "gary-attempts-badge--warn" : ""
                }`}
              >
                {plural(task.attempts.length, "attempt")}
              </span>
            )}
          </div>
          {column === "ready" || task.status === "orphaned" ? (
            <button
              type="button"
              className="gary-btn gary-btn--xs gary-btn--secondary"
              onClick={(e) => {
                e.stopPropagation();
                void handleCopyStarterPrompt(task);
              }}
              disabled={starterLoadingId === task.task_id}
              title="Copy the prompt that starts an agent on this task"
            >
              {copiedTaskId === task.task_id
                ? "Copied!"
                : starterLoadingId === task.task_id
                  ? "Copying..."
                  : "Copy prompt"}
            </button>
          ) : column === "review" && onInspectTask ? (
            <button
              type="button"
              className="gary-btn gary-btn--xs gary-btn--primary"
              onClick={(e) => {
                e.stopPropagation();
                onInspectTask(task.task_id, "review");
              }}
            >
              Review
            </button>
          ) : null}
        </div>
      </div>
    );
  };

  const activeFocusTaskId = hoveredTaskId ?? selectedTaskId;

  return (
    <section className="gary-view gary-board-view" aria-label="Tasks">
      <header className="gary-view-toolbar gary-tasks-toolbar">
        <h2 className="gary-view-title">Tasks</h2>
        {switcher}
        <input
          type="search"
          className="gary-input gary-search-input gary-tasks-toolbar__search"
          placeholder="Filter by name, ID or file..."
          value={searchQuery}
          onChange={(e) => setSearchQuery(e.target.value)}
          aria-label="Filter tasks"
        />
      </header>

      <div className="gary-board-workspace">
        <div className="gary-board-main">
          {snapshot.tasks.length === 0 ? (
            <div className="gary-empty-state">
              <p>
                No tasks yet. Home shows how to get a plan for {snapshot.project_name}.
              </p>
            </div>
          ) : mode === "kanban" ? (
            <div className="gary-kanban-grid">
              {KANBAN_COLUMNS.filter(
                // Being stuck is an exception, so its column only appears when needed.
                (col) => col.id !== "orphaned" || groupedKanban.orphaned.length > 0,
              ).map((col) => {
                const all = groupedKanban[col.id];
                const hideOlder =
                  col.id === "done" && !showAllDone && !searchQuery.trim();
                const items = hideOlder ? all.slice(0, DONE_PREVIEW) : all;
                return (
                  <div
                    key={col.id}
                    className={`gary-kanban-column gary-kanban-column--${col.id}`}
                    data-column={col.id}
                  >
                    <div className="gary-kanban-column__header">
                      <div>
                        <h3 className="gary-kanban-column__title">{STAGE_LABELS[col.id]}</h3>
                        <span className="gary-kanban-column__desc">{col.description}</span>
                      </div>
                      <span className="gary-count-badge">{all.length}</span>
                    </div>
                    <div className="gary-kanban-column__body">
                      {items.length === 0 ? (
                        <div className="gary-column-empty">No tasks</div>
                      ) : (
                        items.map((task) => renderTaskCard(task, false))
                      )}
                      {all.length > items.length && (
                        <button
                          type="button"
                          className="gary-btn gary-btn--xs gary-btn--ghost"
                          onClick={() => setShowAllDone(true)}
                        >
                          Show {all.length - items.length} older
                        </button>
                      )}
                    </div>
                  </div>
                );
              })}
            </div>
          ) : (
            <div
              ref={dagContainerRef}
              className="gary-dag-canvas"
              onScroll={() => measureDagEdges()}
            >
              <svg
                className="gary-dag-edges"
                width={dagSize.width || "100%"}
                height={dagSize.height || "100%"}
                aria-hidden="true"
              >
                <defs>
                  <marker
                    id="gary-dag-arrow-pending"
                    viewBox="0 0 10 10"
                    refX="8"
                    refY="5"
                    markerWidth="6"
                    markerHeight="6"
                    orient="auto-start-reverse"
                  >
                    <path d="M 0 1 L 10 5 L 0 9 z" fill="currentColor" />
                  </marker>
                  <marker
                    id="gary-dag-arrow-done"
                    viewBox="0 0 10 10"
                    refX="8"
                    refY="5"
                    markerWidth="6"
                    markerHeight="6"
                    orient="auto-start-reverse"
                  >
                    <path d="M 0 1 L 10 5 L 0 9 z" fill="currentColor" />
                  </marker>
                </defs>
                {dagEdges.map((edge) => {
                  const dx = Math.max(40, Math.abs(edge.x2 - edge.x1) * 0.45);
                  const d = `M ${edge.x1} ${edge.y1} C ${edge.x1 + dx} ${edge.y1}, ${
                    edge.x2 - dx
                  } ${edge.y2}, ${edge.x2} ${edge.y2}`;
                  const isHighlighted =
                    activeFocusTaskId !== null &&
                    (edge.fromId === activeFocusTaskId || edge.toId === activeFocusTaskId);
                  return (
                    <path
                      key={edge.id}
                      d={d}
                      fill="none"
                      className={`gary-dag-edge ${
                        edge.satisfied
                          ? "gary-dag-edge--satisfied"
                          : "gary-dag-edge--pending"
                      }${isHighlighted ? " gary-dag-edge--highlighted" : ""}`}
                      data-from={edge.fromId}
                      data-to={edge.toId}
                      data-satisfied={edge.satisfied ? "true" : "false"}
                      markerEnd={
                        edge.satisfied
                          ? "url(#gary-dag-arrow-done)"
                          : "url(#gary-dag-arrow-pending)"
                      }
                    />
                  );
                })}
              </svg>

              <div className="gary-dag-waves">
                {effectiveWaves.map((wave) => {
                  const waveTasks = wave.task_ids
                    .map((id) => taskMap.get(id))
                    .filter((t): t is TaskDto => Boolean(t && filteredTaskIds.has(t.task_id)));
                  const launchableCount = waveTasks.filter(
                    (t) => taskStage(t, taskMap) === "ready",
                  ).length;
                  const allDone =
                    waveTasks.length > 0 && waveTasks.every((t) => t.status === "done");

                  return (
                    <div key={wave.wave_number} className="gary-wave-column">
                      <div className="gary-wave-column__header">
                        <div className="gary-wave-column__title-row">
                          <h3 className="gary-wave-column__title">
                            Step {wave.wave_number}
                          </h3>
                          <span
                            className={`gary-badge gary-badge--wave-mode gary-badge--${wave.mode}`}
                          >
                            {wave.mode === "parallel" ? "side by side" : "one at a time"}
                          </span>
                        </div>
                        <div className="gary-wave-column__meta">
                          {allDone ? (
                            <span className="gary-wave-status gary-wave-status--done">
                              Completed
                            </span>
                          ) : launchableCount > 0 ? (
                            <span className="gary-wave-status gary-wave-status--ready">
                              {launchableCount} ready to start
                            </span>
                          ) : (
                            <span className="gary-wave-status gary-wave-status--waiting">
                              {wave.blocked_by_waves.length > 0
                                ? `After step ${wave.blocked_by_waves.join(", ")}`
                                : "Waiting"}
                            </span>
                          )}
                        </div>
                      </div>

                      {(wave.overlaps ?? []).map((o) => (
                        <p
                          key={`${o.task_a}-${o.task_b}`}
                          className="gary-task-card__waiting"
                          title={o.modules.join("\n")}
                        >
                          {o.task_a} and {o.task_b} change the same files. Do one after the
                          other.
                        </p>
                      ))}

                      <div className="gary-wave-column__tasks">
                        {waveTasks.length === 0 ? (
                          <div className="gary-column-empty">No matching tasks</div>
                        ) : (
                          waveTasks.map((task) => renderTaskCard(task, true))
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}
        </div>

        {selectedTask && (
          <aside
            className="gary-inspector-drawer"
            role="dialog"
            aria-label={`Task ${selectedTask.task_id} details`}
          >
            <div className="gary-inspector-drawer__header">
              <div>
                <div className="gary-inspector-drawer__eyebrow">
                  <span className="gary-task-id">{selectedTask.task_id}</span>
                  <span
                    className={`gary-badge gary-badge--status-${taskStage(
                      selectedTask,
                      taskMap,
                    )}`}
                  >
                    {STAGE_LABELS[taskStage(selectedTask, taskMap)]}
                  </span>
                  <span className="gary-badge gary-badge--wave">
                    Step {selectedTask.wave}
                  </span>
                </div>
                <h3 className="gary-inspector-drawer__title">{selectedTask.title}</h3>
              </div>
              <button
                type="button"
                className="gary-btn gary-btn--icon"
                onClick={() => setSelectedTaskId(null)}
                aria-label="Close details"
              >
                ×
              </button>
            </div>

            {selectedTask.status !== "done" && (
              <div className="gary-inspector-drawer__actions">
                {selectedTask.status === "review" && onInspectTask ? (
                  <button
                    type="button"
                    className="gary-btn gary-btn--primary"
                    onClick={() => onInspectTask(selectedTask.task_id, "review")}
                  >
                    Review changes
                  </button>
                ) : selectedTask.status === "blocked" ? null : (
                  <button
                    type="button"
                    className="gary-btn gary-btn--primary"
                    onClick={() => void handleCopyStarterPrompt(selectedTask)}
                    disabled={starterLoadingId === selectedTask.task_id}
                  >
                    {copiedTaskId === selectedTask.task_id
                      ? "Copied starter prompt!"
                      : starterLoadingId === selectedTask.task_id
                        ? "Copying..."
                        : "Copy starter prompt"}
                  </button>
                )}
                <button
                  type="button"
                  className="gary-btn gary-btn--ghost"
                  title="Stop this attempt and start the task again with new guidance"
                  onClick={() => {
                    setRethinkOpen((prev) => !prev);
                    setRethinkError(null);
                  }}
                >
                  Start over with a note
                </button>
              </div>
            )}

            {selectedWaiting && (
              <div className="gary-alert gary-alert--amber">{selectedWaiting}</div>
            )}

            {starterError && (
              <div className="gary-alert gary-alert--amber">{starterError}</div>
            )}

            {starterPrompt && starterPrompt.task_id === selectedTask.task_id && (
              <div className="gary-starter-preview">
                <div className="gary-starter-preview__header">
                  <span>
                    Starter prompt
                    {starterPrompt.can_start_now ? "" : " (this task can't start yet)"}
                  </span>
                  <button
                    type="button"
                    className="gary-btn gary-btn--xs gary-btn--ghost"
                    onClick={() => setStarterPrompt(null)}
                  >
                    Hide
                  </button>
                </div>
                <pre className="gary-code-block gary-starter-preview__code">
                  {starterPrompt.prompt_text}
                </pre>
              </div>
            )}

            {rethinkOpen && (
              <form className="gary-rethink-box" onSubmit={handleConfirmRethink}>
                <h4 className="gary-rethink-box__title">
                  Start {selectedTask.task_id} over
                </h4>
                <p className="gary-rethink-box__desc">
                  The task goes back to “Ready to start”. The next agent sees your note and
                  what was already tried.
                </p>
                <textarea
                  className="gary-textarea"
                  rows={3}
                  placeholder="What should the next attempt do differently?"
                  value={rethinkNote}
                  onChange={(e) => setRethinkNote(e.target.value)}
                  disabled={rethinkSubmitting}
                />
                {rethinkError && (
                  <div className="gary-alert gary-alert--red">{rethinkError}</div>
                )}
                <div className="gary-rethink-box__buttons">
                  <button
                    type="button"
                    className="gary-btn gary-btn--ghost"
                    onClick={() => setRethinkOpen(false)}
                    disabled={rethinkSubmitting}
                  >
                    Cancel
                  </button>
                  <button
                    type="submit"
                    className="gary-btn gary-btn--warn"
                    disabled={rethinkSubmitting}
                  >
                    {rethinkSubmitting ? "Working..." : "Start over"}
                  </button>
                </div>
              </form>
            )}

            <div className="gary-inspector-drawer__body">
              <div className="gary-inspector-section">
                <h4>What to build</h4>
                <p className="gary-inspector-text">
                  {selectedTask.spec || "No description."}
                </p>
              </div>

              <div className="gary-inspector-section">
                <h4>Done when</h4>
                <p className="gary-inspector-text">
                  {selectedTask.acceptance_criteria || "Not specified."}
                </p>
              </div>

              <div className="gary-inspector-section">
                <h4>Waits for</h4>
                {selectedTask.depends_on.length === 0 ? (
                  <span className="gary-muted">None</span>
                ) : (
                  <div className="gary-chip-list">
                    {selectedTask.depends_on.map((depId) => {
                      const dep = taskMap.get(depId);
                      const isDone = dep?.status === "done";
                      return (
                        <button
                          key={depId}
                          type="button"
                          className={`gary-dep-pill gary-dep-pill--interactive ${
                            isDone ? "gary-dep-pill--done" : "gary-dep-pill--pending"
                          }`}
                          onClick={() => dep && setSelectedTaskId(dep.task_id)}
                        >
                          {depId} ({dep?.status ?? "missing"})
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>

              <div className="gary-inspector-section">
                <h4>Files it may change</h4>
                {selectedTask.modules.length === 0 ? (
                  <span className="gary-muted">None declared</span>
                ) : (
                  <ul className="gary-module-list">
                    {selectedTask.modules.map((mod) => {
                      const locks = lockByModule.get(mod) ?? [];
                      return (
                        <li key={mod} className="gary-module-list__item">
                          <code className="gary-code-inline">{mod}</code>
                          {locks.map((lk) => (
                            <span
                              key={lk.lock_id}
                              className="gary-badge gary-badge--lock"
                              title={lk.reason}
                            >
                              locked by {lk.locked_by}
                            </span>
                          ))}
                        </li>
                      );
                    })}
                  </ul>
                )}
              </div>

              <div className="gary-inspector-section">
                <h4>Where it runs</h4>
                <dl className="gary-kv-list">
                  <dt>Branch</dt>
                  <dd>
                    <code className="gary-code-inline">
                      {selectedTask.branch_name ?? "Created when the task starts"}
                    </code>
                  </dd>
                  <dt>Folder</dt>
                  <dd>
                    <code className="gary-code-inline">
                      {selectedTask.worktree_path ?? "Created when the task starts"}
                    </code>
                  </dd>
                  <dt>Agent</dt>
                  <dd>
                    {selectedTask.assigned_session_id
                      ? (() => {
                          const s = sessionMap.get(selectedTask.assigned_session_id);
                          return s
                            ? `${s.model ?? s.client_name} (${s.session_id.slice(0, 8)}… · ${
                                s.is_alive ? "connected" : "disconnected"
                              })`
                            : selectedTask.assigned_session_id;
                        })()
                      : "Nobody yet"}
                  </dd>
                </dl>
              </div>

              <div className="gary-inspector-section">
                <h4>History</h4>
                {selectedTask.attempts.length === 0 ? (
                  <span className="gary-muted">Nothing yet.</span>
                ) : (
                  <div className="gary-attempts-list">
                    {selectedTask.attempts.map((attempt) => (
                      <div
                        key={attempt.attempt_id}
                        className={`gary-attempt-card gary-attempt-card--${attempt.outcome}`}
                      >
                        <div className="gary-attempt-card__header">
                          <span className="gary-badge">#{attempt.attempt_id}</span>
                          <span className="gary-attempt-outcome">{attempt.outcome}</span>
                          {attempt.model && (
                            <span className="gary-attempt-model">{attempt.model}</span>
                          )}
                          <span className="gary-attempt-time">
                            {formatTimestamp(attempt.created_at)}
                          </span>
                        </div>

                        <p className="gary-attempt-summary">{attempt.summary}</p>

                        {attempt.rejected_approach && (
                          <div className="gary-attempt-callout gary-attempt-callout--rejected">
                            <strong>Rejected Approach:</strong>
                            <p>{attempt.rejected_approach}</p>
                          </div>
                        )}

                        {attempt.error_log && (
                          <div className="gary-attempt-callout gary-attempt-callout--error">
                            <strong>Error Log:</strong>
                            <pre className="gary-code-block">{attempt.error_log}</pre>
                          </div>
                        )}

                        {attempt.diff_summary && (
                          <div className="gary-attempt-diff-summary">
                            <strong>Diff Summary:</strong> {attempt.diff_summary}
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </aside>
        )}
      </div>
    </section>
  );
}

export default BoardView;
