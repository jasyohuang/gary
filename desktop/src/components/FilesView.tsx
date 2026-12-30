import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  CollisionAlertDto,
  DesktopSnapshot,
  GraphSliceDto,
  LockDto,
  RadarNodeDto,
} from "../types/gary";
import { plural } from "../lib/tasks";
import { GraphExplorer } from "./GraphExplorer";

export interface FilesViewProps {
  snapshot: DesktopSnapshot;
  onFetchGraphSlice: (target: string, depth?: number) => Promise<GraphSliceDto>;
  onLock: (modulePath: string, reason: string) => Promise<void>;
  onReleaseLocks: (lockIds: number[]) => Promise<void>;
  onReindex: () => Promise<void>;
  focusedFilePath?: string | null;
  onClearFocusedFile?: () => void;
  onNotify?: (message: string) => void;
}

type FilterMode = "all" | "collisions" | "locked" | "touched";

/** Small projects open fully; larger ones start with their top folders closed. */
const EXPAND_ALL_LIMIT = 60;
const ROW_HEIGHT = 34;
/** Rows drawn above and below the visible part, so fast scrolling shows no gaps. */
const OVERSCAN = 12;

function initiallyCollapsed(nodes: RadarNodeDto[]): Set<string> {
  if (nodes.length <= EXPAND_ALL_LIMIT) return new Set();
  return new Set(nodes.filter((n) => n.is_dir).map((n) => n.file_path));
}

function isDescendantOfCollapsed(
  node: RadarNodeDto,
  collapsedPaths: Set<string>,
): boolean {
  if (collapsedPaths.size === 0) return false;
  // Walk up the parents: far fewer steps than checking every collapsed folder.
  let slash = node.file_path.lastIndexOf("/");
  while (slash > 0) {
    if (collapsedPaths.has(node.file_path.slice(0, slash))) return true;
    slash = node.file_path.lastIndexOf("/", slash - 1);
  }
  return false;
}

/** Every lock that keeps `path` locked: on it, or on a folder it is in. */
function coveringLocks(path: string, locks: LockDto[]): LockDto[] {
  return locks.filter(
    (l) => l.module_path === path || path.startsWith(`${l.module_path}/`),
  );
}

export function FilesView({
  snapshot,
  onFetchGraphSlice,
  onLock,
  onReleaseLocks,
  onReindex,
  focusedFilePath,
  onClearFocusedFile,
  onNotify,
}: FilesViewProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [filterMode, setFilterMode] = useState<FilterMode>("all");
  const [collapsedDirs, setCollapsedDirs] = useState<Set<string>>(() =>
    initiallyCollapsed(snapshot.radar_nodes),
  );
  const [scrollTop, setScrollTop] = useState(0);
  const [viewportHeight, setViewportHeight] = useState(600);
  const tableRef = useRef<HTMLDivElement | null>(null);
  const [lockReason, setLockReason] = useState("");
  const [togglingLockPath, setTogglingLockPath] = useState<string | null>(null);
  const [unlockRequest, setUnlockRequest] = useState<{
    path: string;
    locks: LockDto[];
  } | null>(null);
  const [lockError, setLockError] = useState<string | null>(null);
  const [reindexing, setReindexing] = useState(false);
  const [reindexError, setReindexError] = useState<string | null>(null);

  // Graph explorer state
  const [selectedTarget, setSelectedTarget] = useState<string | null>(null);
  const [depth, setDepth] = useState<1 | 2>(1);
  const [slice, setSlice] = useState<GraphSliceDto | null>(null);
  const [graphLoading, setGraphLoading] = useState(false);
  const [graphError, setGraphError] = useState<string | null>(null);
  const [customTargetInput, setCustomTargetInput] = useState("");

  const fetchSeqRef = useRef(0);
  const autoInitializedRef = useRef(false);
  const lastHandledFocusRef = useRef<string | null>(null);

  const loadGraphSlice = useCallback(
    async (target: string, targetDepth: 1 | 2) => {
      const trimmed = target.trim();
      if (!trimmed) return;
      const seq = ++fetchSeqRef.current;
      setSelectedTarget(trimmed);
      setGraphLoading(true);
      setGraphError(null);
      try {
        const result = await onFetchGraphSlice(trimmed, targetDepth);
        if (fetchSeqRef.current === seq) {
          setSlice(result);
        }
      } catch (err) {
        if (fetchSeqRef.current === seq) {
          setGraphError(
            err instanceof Error ? err.message : `Failed to query graph for ${trimmed}`,
          );
        }
      } finally {
        if (fetchSeqRef.current === seq) {
          setGraphLoading(false);
        }
      }
    },
    [onFetchGraphSlice],
  );

  // Auto-select first collision file or first file node once when data is available
  useEffect(() => {
    if (autoInitializedRef.current || selectedTarget !== null) return;
    const collisionFile = snapshot.collisions[0]?.file;
    const firstFile = snapshot.radar_nodes.find((n) => !n.is_dir)?.file_path;
    const initial = collisionFile ?? firstFile ?? null;
    if (initial) {
      autoInitializedRef.current = true;
      void loadGraphSlice(initial, depth);
    }
  }, [snapshot.collisions, snapshot.radar_nodes, selectedTarget, depth, loadGraphSlice]);

  // Deep-link focus to a specific file path
  useEffect(() => {
    if (!focusedFilePath) {
      lastHandledFocusRef.current = null;
      return;
    }
    if (lastHandledFocusRef.current === focusedFilePath) return;
    lastHandledFocusRef.current = focusedFilePath;
    autoInitializedRef.current = true;
    setFilterMode("all");
    setSearchQuery("");
    setCollapsedDirs((prev) => {
      if (prev.size === 0) return prev;
      let changed = false;
      const next = new Set(prev);
      for (const dirPath of prev) {
        if (
          dirPath &&
          focusedFilePath !== dirPath &&
          focusedFilePath.startsWith(`${dirPath}/`)
        ) {
          next.delete(dirPath);
          changed = true;
        }
      }
      return changed ? next : prev;
    });
    void loadGraphSlice(focusedFilePath, depth);
    onClearFocusedFile?.();
  }, [focusedFilePath, depth, loadGraphSlice, onClearFocusedFile]);

  const handleSelectTarget = useCallback(
    (target: string, requestedDepth?: number) => {
      const nextDepth: 1 | 2 = requestedDepth === 2 ? 2 : requestedDepth === 1 ? 1 : depth;
      if (nextDepth !== depth) {
        setDepth(nextDepth);
      }
      void loadGraphSlice(target, nextDepth);
    },
    [depth, loadGraphSlice],
  );

  const handleDepthChange = useCallback(
    (nextDepth: 1 | 2) => {
      setDepth(nextDepth);
      if (selectedTarget) {
        void loadGraphSlice(selectedTarget, nextDepth);
      }
    },
    [selectedTarget, loadGraphSlice],
  );

  const handleToggleCollapse = (dirPath: string) => {
    setCollapsedDirs((prev) => {
      const next = new Set(prev);
      if (next.has(dirPath)) {
        next.delete(dirPath);
      } else {
        next.add(dirPath);
      }
      return next;
    });
  };

  const changeLock = async (path: string, done: string, change: () => Promise<void>) => {
    setTogglingLockPath(path);
    setLockError(null);
    try {
      await change();
      onNotify?.(`${done} ${path}`);
    } catch (err) {
      setLockError(err instanceof Error ? err.message : "Could not change the lock.");
    } finally {
      setTogglingLockPath(null);
    }
  };

  const unlock = (path: string, locks: LockDto[]) =>
    changeLock(path, "Unlocked", () => onReleaseLocks(locks.map((l) => l.lock_id)));

  const handleToggleLock = (node: RadarNodeDto) => {
    const path = node.file_path;
    if (!node.lock) {
      void changeLock(path, "Locked", () =>
        onLock(path, lockReason.trim() || "Locked by you in Gary"),
      );
      return;
    }
    const covering = coveringLocks(path, snapshot.locks);
    const locks = covering.length > 0 ? covering : [node.lock];
    // Your own lock on exactly this row goes at once; anything else is shown first.
    if (locks.every((l) => l.locked_by === "human" && l.module_path === path)) {
      void unlock(path, locks);
    } else {
      setUnlockRequest({ path, locks });
    }
  };

  useEffect(() => {
    if (!unlockRequest) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") setUnlockRequest(null);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [unlockRequest]);

  const handleReindex = async () => {
    setReindexing(true);
    setReindexError(null);
    try {
      await onReindex();
      onNotify?.("Code re-indexed");
      if (selectedTarget) {
        void loadGraphSlice(selectedTarget, depth);
      }
    } catch (err) {
      setReindexError(err instanceof Error ? err.message : "Could not re-index the code.");
    } finally {
      setReindexing(false);
    }
  };

  const handleCustomGraphSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!customTargetInput.trim()) return;
    void loadGraphSlice(customTargetInput, depth);
  };

  const sortedCollisions = useMemo(() => {
    const list = [...snapshot.collisions];
    list.sort((a, b) => {
      if (a.severity === b.severity) return a.file.localeCompare(b.file);
      return a.severity === "red" ? -1 : 1;
    });
    return list;
  }, [snapshot.collisions]);

  const redCount = useMemo(
    () => snapshot.collisions.filter((c) => c.severity === "red").length,
    [snapshot.collisions],
  );
  const amberCount = useMemo(
    () => snapshot.collisions.filter((c) => c.severity === "amber").length,
    [snapshot.collisions],
  );

  const visibleNodes = useMemo(() => {
    const q = searchQuery.trim().toLowerCase();
    const isFiltering = q.length > 0 || filterMode !== "all";

    return snapshot.radar_nodes.filter((node) => {
      if (!isFiltering && isDescendantOfCollapsed(node, collapsedDirs)) {
        return false;
      }

      if (filterMode === "collisions" && !node.collision) return false;
      if (filterMode === "locked" && !node.lock) return false;
      if (filterMode === "touched" && node.active_touches === 0) return false;

      if (!q) return true;
      return (
        node.name.toLowerCase().includes(q) ||
        node.file_path.toLowerCase().includes(q) ||
        (node.language?.toLowerCase().includes(q) ?? false) ||
        node.touching_tasks.some((t) => t.toLowerCase().includes(q))
      );
    });
  }, [snapshot.radar_nodes, searchQuery, filterMode, collapsedDirs]);

  // Only the rows on screen are drawn: a large project has thousands.
  useEffect(() => {
    const el = tableRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(() => {
      if (el.clientHeight > 0) setViewportHeight(el.clientHeight);
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    if (tableRef.current) tableRef.current.scrollTop = 0;
    setScrollTop(0);
  }, [searchQuery, filterMode]);

  // Collapsing folders can leave the scroll position past the end.
  const maxFirst = Math.max(0, visibleNodes.length - Math.ceil(viewportHeight / ROW_HEIGHT));
  const firstRow = Math.max(
    0,
    Math.min(Math.floor(scrollTop / ROW_HEIGHT), maxFirst) - OVERSCAN,
  );
  const lastRow = Math.min(
    visibleNodes.length,
    firstRow + Math.ceil(viewportHeight / ROW_HEIGHT) + OVERSCAN * 2,
  );
  const drawnNodes = visibleNodes.slice(firstRow, lastRow);

  // Bring a file opened from another view into sight.
  const pendingRevealRef = useRef<string | null>(null);
  if (focusedFilePath) pendingRevealRef.current = focusedFilePath;
  useEffect(() => {
    const target = pendingRevealRef.current;
    if (!target || !tableRef.current) return;
    const index = visibleNodes.findIndex((n) => n.file_path === target);
    if (index < 0) return;
    pendingRevealRef.current = null;
    tableRef.current.scrollTop = Math.max(0, index * ROW_HEIGHT - viewportHeight / 2);
  }, [visibleNodes, viewportHeight]);

  return (
    <section className="gary-view gary-radar-view" aria-label="Files">
      <header className="gary-view-toolbar gary-radar-toolbar">
        <div className="gary-radar-toolbar__left">
          <h2 className="gary-view-title">Files</h2>
          <div className="gary-radar-stats">
            <span className="gary-stat-pill">
              {plural(snapshot.radar_nodes.filter((n) => !n.is_dir).length, "file")}
            </span>
            <span className="gary-stat-pill">{plural(snapshot.locks.length, "lock")}</span>
            {redCount > 0 && (
              <span className="gary-stat-pill gary-stat-pill--red">
                {plural(redCount, "conflict")}
              </span>
            )}
            {amberCount > 0 && (
              <span className="gary-stat-pill gary-stat-pill--amber">
                {plural(amberCount, "possible conflict")}
              </span>
            )}
          </div>
        </div>

        <div className="gary-radar-toolbar__right">
          <input
            type="text"
            className="gary-input gary-lock-reason-input"
            placeholder="Reason for locking (optional)"
            value={lockReason}
            onChange={(e) => setLockReason(e.target.value)}
            aria-label="Optional lock reason"
          />
          <button
            type="button"
            className="gary-btn gary-btn--secondary"
            onClick={() => void handleReindex()}
            disabled={reindexing}
          >
            {reindexing ? "Scanning..." : "Re-index code"}
          </button>
        </div>
      </header>

      {reindexError && (
        <div className="gary-alert gary-alert--red">{reindexError}</div>
      )}
      {lockError && <div className="gary-alert gary-alert--red">{lockError}</div>}

      {sortedCollisions.length > 0 && (
        <div className="gary-collision-banners" role="region" aria-label="Collision alerts">
          {sortedCollisions.map((alert: CollisionAlertDto, idx: number) => (
            <div
              key={`${alert.file}:${alert.task_a}:${alert.task_b}:${idx}`}
              className={`gary-collision-banner gary-collision-banner--${alert.severity}`}
              data-severity={alert.severity}
            >
              <span
                className={`gary-badge gary-badge--collision-${alert.severity}`}
              >
                {alert.severity === "red" ? "Conflict" : "Possible conflict"}
              </span>
              <span className="gary-collision-banner__tasks">
                <strong>{alert.task_a}</strong> and <strong>{alert.task_b}</strong> both affect
              </span>
              <button
                type="button"
                className="gary-link-btn gary-collision-banner__file"
                onClick={() => void loadGraphSlice(alert.file, depth)}
                title="Show how this file is connected"
              >
                <code>{alert.file}</code>
              </button>
            </div>
          ))}
        </div>
      )}

      <div className="gary-radar-split">
        <div className="gary-radar-table-pane">
          <div className="gary-radar-filters">
            <input
              type="search"
              className="gary-input gary-search-input"
              placeholder="Search files or task IDs..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              aria-label="Search files"
            />
            <div className="gary-segmented-control" role="group" aria-label="Show">
              {(
                [
                  ["all", "All"],
                  ["collisions", "Conflicts"],
                  ["locked", "Locked"],
                  ["touched", "Being changed"],
                ] as const
              ).map(([id, label]) => (
                <button
                  key={id}
                  type="button"
                  className={`gary-segmented-btn${
                    filterMode === id ? " gary-segmented-btn--active" : ""
                  }`}
                  onClick={() => setFilterMode(id)}
                >
                  {label}
                </button>
              ))}
            </div>
          </div>

          <div
            ref={tableRef}
            className="gary-radar-table-wrap"
            onScroll={(e) => setScrollTop(e.currentTarget.scrollTop)}
          >
            {visibleNodes.length === 0 ? (
              <div className="gary-empty-state">
                {snapshot.radar_nodes.length === 0
                  ? "No code has been scanned yet. Choose Re-index code to scan this project."
                  : "No files match."}
              </div>
            ) : (
              <table className="gary-radar-table">
                <colgroup>
                  <col />
                  <col className="gary-radar-col--num" />
                  <col className="gary-radar-col--num" />
                  <col className="gary-radar-col--tasks" />
                  <col className="gary-radar-col--lock" />
                </colgroup>
                <thead>
                  <tr>
                    <th>File</th>
                    <th className="gary-num-col" title="How many places use this file">
                      Used by
                    </th>
                    <th className="gary-num-col" title="How many things this file uses">
                      Uses
                    </th>
                    <th title="Tasks changing this file right now">Tasks</th>
                    <th>Lock</th>
                  </tr>
                </thead>
                <tbody>
                  {firstRow > 0 ? (
                    <tr aria-hidden="true" style={{ height: firstRow * ROW_HEIGHT }} />
                  ) : null}
                  {drawnNodes.map((node) => {
                    const isCollapsed = collapsedDirs.has(node.file_path);
                    const isSelected = selectedTarget === node.file_path;
                    const isToggling = togglingLockPath === node.file_path;
                    const indentPx = Math.max(0, node.depth) * 16;

                    return (
                      <tr
                        key={node.key}
                        className={`gary-radar-row${
                          node.is_dir ? " gary-radar-row--dir" : ""
                        }${isSelected ? " gary-radar-row--selected" : ""}${
                          node.collision
                            ? ` gary-radar-row--collision-${node.collision}`
                            : ""
                        }`}
                        data-selected={isSelected ? "true" : "false"}
                        data-collision={node.collision ?? undefined}
                      >
                        <td className="gary-radar-cell-name">
                          <div
                            className="gary-radar-tree-item"
                            style={{ paddingLeft: `${indentPx}px` }}
                          >
                            {node.is_dir ? (
                              <button
                                type="button"
                                className="gary-tree-toggle"
                                onClick={() => handleToggleCollapse(node.file_path)}
                                aria-label={
                                  isCollapsed
                                    ? `Expand ${node.name}`
                                    : `Collapse ${node.name}`
                                }
                                aria-expanded={!isCollapsed}
                              >
                                {isCollapsed ? "▸" : "▾"}
                              </button>
                            ) : (
                              <span className="gary-tree-leaf-spacer" aria-hidden="true">
                                •
                              </span>
                            )}
                            <button
                              type="button"
                              className="gary-radar-node-btn"
                              onClick={() =>
                                node.is_dir
                                  ? handleToggleCollapse(node.file_path)
                                  : void loadGraphSlice(node.file_path, depth)
                              }
                              title={node.file_path}
                            >
                              <span className="gary-radar-node-name">{node.name}</span>
                              {node.is_dir && (
                                <span className="gary-muted">
                                  {plural(node.file_count, "file")}
                                </span>
                              )}
                            </button>
                          </div>
                        </td>

                        <td className="gary-num-col">{node.fan_in}</td>
                        <td className="gary-num-col">{node.fan_out}</td>

                        <td>
                          {node.active_touches > 0 ? (
                            <div
                              className="gary-chip-list"
                              title={node.touching_tasks.join(", ")}
                            >
                              <span className="gary-task-id-mini">
                                {node.touching_tasks[0]}
                              </span>
                              {node.touching_tasks.length > 1 && (
                                <span className="gary-radar-more-tasks">
                                  +{node.touching_tasks.length - 1}
                                </span>
                              )}
                            </div>
                          ) : (
                            <span className="gary-muted">—</span>
                          )}
                        </td>

                        <td className="gary-radar-cell-lock">
                          {node.lock ? (
                            <span
                              className={`gary-badge gary-badge--lock gary-badge--locked-by-${node.lock.locked_by}`}
                              title={node.lock.reason}
                            >
                              {node.lock.task_id ?? node.lock.locked_by}
                            </span>
                          ) : null}
                          <button
                            type="button"
                            className={`gary-btn gary-btn--xs ${
                              node.lock ? "gary-btn--danger-ghost" : "gary-btn--ghost"
                            }`}
                            onClick={() => handleToggleLock(node)}
                            disabled={isToggling}
                            title={
                              node.lock
                                ? `Unlock ${node.file_path}`
                                : `Lock ${node.file_path}`
                            }
                          >
                            {isToggling
                              ? "..."
                              : node.lock
                                ? "Unlock"
                                : "Lock"}
                          </button>
                        </td>
                      </tr>
                    );
                  })}
                  {lastRow < visibleNodes.length ? (
                    <tr
                      aria-hidden="true"
                      style={{ height: (visibleNodes.length - lastRow) * ROW_HEIGHT }}
                    />
                  ) : null}
                </tbody>
              </table>
            )}
          </div>
        </div>

        <div className="gary-radar-graph-pane">
          <form className="gary-graph-quick-jump" onSubmit={handleCustomGraphSubmit}>
            <input
              type="text"
              className="gary-input"
              placeholder="Look up a file or function..."
              value={customTargetInput}
              onChange={(e) => setCustomTargetInput(e.target.value)}
              aria-label="Query graph target"
            />
            <button type="submit" className="gary-btn gary-btn--secondary">
              Look up
            </button>
          </form>

          {graphError && (
            <div className="gary-alert gary-alert--red">{graphError}</div>
          )}

          <GraphExplorer
            slice={slice}
            loading={graphLoading}
            onSelectTarget={handleSelectTarget}
            depth={depth}
            onDepthChange={handleDepthChange}
          />
        </div>
      </div>

      {unlockRequest && (
        <div
          className="gary-modal-backdrop"
          role="presentation"
          onClick={() => setUnlockRequest(null)}
        >
          <div
            className="gary-modal gary-gate-modal"
            role="dialog"
            aria-modal="true"
            aria-labelledby="gary-unlock-modal-title"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="gary-modal__header">
              <h3 id="gary-unlock-modal-title">Unlock {unlockRequest.path}?</h3>
            </div>
            <div className="gary-modal__body">
              <p>Workers will be able to change these again:</p>
              <ul className="gary-unlock-list">
                {unlockRequest.locks.map((l) => (
                  <li key={l.lock_id}>
                    <code className="gary-code-inline">{l.module_path}</code>
                    {l.module_path !== unlockRequest.path && " (the whole folder)"}, locked by{" "}
                    {l.locked_by === "human" ? "you" : `the ${l.locked_by}`}
                    {l.task_id && ` for ${l.task_id}`}
                    <div className="gary-muted">{l.reason}</div>
                  </li>
                ))}
              </ul>
              <div className="gary-modal__footer">
                <button
                  type="button"
                  className="gary-btn gary-btn--ghost"
                  autoFocus
                  onClick={() => setUnlockRequest(null)}
                >
                  Cancel
                </button>
                <button
                  type="button"
                  className="gary-btn gary-btn--danger"
                  onClick={() => {
                    const { path, locks } = unlockRequest;
                    setUnlockRequest(null);
                    void unlock(path, locks);
                  }}
                >
                  Unlock
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </section>
  );
}

export default FilesView;
