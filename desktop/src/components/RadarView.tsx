import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  CollisionAlertDto,
  DesktopSnapshot,
  GraphSliceDto,
  RadarNodeDto,
} from "../types/gary";
import { GraphExplorer } from "./GraphExplorer";

export interface RadarViewProps {
  snapshot: DesktopSnapshot;
  onFetchGraphSlice: (target: string, depth?: number) => Promise<GraphSliceDto>;
  onToggleLock: (modulePath: string, reason?: string | null) => Promise<void>;
  onReindex: () => Promise<void>;
  focusedFilePath?: string | null;
  onClearFocusedFile?: () => void;
  onNotify?: (message: string) => void;
}

type RadarFilterMode = "all" | "collisions" | "locked" | "touched";

function isDescendantOfCollapsed(
  node: RadarNodeDto,
  collapsedPaths: Set<string>,
): boolean {
  if (collapsedPaths.size === 0) return false;
  for (const dirPath of collapsedPaths) {
    if (dirPath && node.file_path !== dirPath && node.file_path.startsWith(`${dirPath}/`)) {
      return true;
    }
  }
  return false;
}

export function RadarView({
  snapshot,
  onFetchGraphSlice,
  onToggleLock,
  onReindex,
  focusedFilePath,
  onClearFocusedFile,
  onNotify,
}: RadarViewProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [filterMode, setFilterMode] = useState<RadarFilterMode>("all");
  const [collapsedDirs, setCollapsedDirs] = useState<Set<string>>(new Set());
  const [lockReason, setLockReason] = useState("");
  const [togglingLockPath, setTogglingLockPath] = useState<string | null>(null);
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

  const handleToggleLock = async (node: RadarNodeDto) => {
    setTogglingLockPath(node.file_path);
    setLockError(null);
    try {
      const reasonToSend = node.lock ? null : lockReason.trim() || "Locked in RadarView";
      await onToggleLock(node.file_path, reasonToSend);
      onNotify?.(
        node.lock ? `Unlocked ${node.file_path}` : `Locked ${node.file_path}`,
      );
    } catch (err) {
      setLockError(err instanceof Error ? err.message : "Failed to toggle module lock.");
    } finally {
      setTogglingLockPath(null);
    }
  };

  const handleReindex = async () => {
    setReindexing(true);
    setReindexError(null);
    try {
      await onReindex();
      onNotify?.("CodeGraph reindexed");
      if (selectedTarget) {
        void loadGraphSlice(selectedTarget, depth);
      }
    } catch (err) {
      setReindexError(err instanceof Error ? err.message : "Failed to reindex CodeGraph.");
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

  return (
    <section className="gary-view gary-radar-view" aria-label="Module Radar and CodeGraph">
      <header className="gary-view-toolbar gary-radar-toolbar">
        <div className="gary-radar-toolbar__left">
          <h2 className="gary-view-title">Module Radar</h2>
          <div className="gary-radar-stats">
            <span className="gary-stat-pill">
              Nodes: {snapshot.radar_nodes.length}
            </span>
            <span className="gary-stat-pill">Locks: {snapshot.locks.length}</span>
            {redCount > 0 && (
              <span className="gary-stat-pill gary-stat-pill--red">
                Red Collisions: {redCount}
              </span>
            )}
            {amberCount > 0 && (
              <span className="gary-stat-pill gary-stat-pill--amber">
                Amber Alerts: {amberCount}
              </span>
            )}
          </div>
        </div>

        <div className="gary-radar-toolbar__right">
          <input
            type="text"
            className="gary-input gary-lock-reason-input"
            placeholder="Lock reason (optional)..."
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
            {reindexing ? "Reindexing..." : "Reindex CodeGraph"}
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
                {alert.severity.toUpperCase()} COLLISION
              </span>
              <span className="gary-collision-banner__tasks">
                <strong>{alert.task_a}</strong> × <strong>{alert.task_b}</strong>
              </span>
              <button
                type="button"
                className="gary-link-btn gary-collision-banner__file"
                onClick={() => void loadGraphSlice(alert.file, depth)}
                title="Inspect collision file in CodeGraph"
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
              placeholder="Search files, modules, languages, or task IDs..."
              value={searchQuery}
              onChange={(e) => setSearchQuery(e.target.value)}
              aria-label="Search radar nodes"
            />
            <div className="gary-segmented-control" role="group" aria-label="Node filters">
              {(
                [
                  ["all", "All"],
                  ["collisions", "Collisions"],
                  ["locked", "Locked"],
                  ["touched", "Active"],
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

          <div className="gary-radar-table-wrap">
            {visibleNodes.length === 0 ? (
              <div className="gary-empty-state">
                {snapshot.radar_nodes.length === 0
                  ? "No indexed CodeGraph nodes yet. Click Reindex CodeGraph to scan."
                  : "No modules match your current search or filter."}
              </div>
            ) : (
              <table className="gary-radar-table">
                <thead>
                  <tr>
                    <th>Module / File</th>
                    <th className="gary-num-col">In</th>
                    <th className="gary-num-col">Out</th>
                    <th>Touches</th>
                    <th>Lock &amp; Risk</th>
                    <th>Action</th>
                  </tr>
                </thead>
                <tbody>
                  {visibleNodes.map((node) => {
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
                              onClick={() => void loadGraphSlice(node.file_path, depth)}
                              title={node.file_path}
                            >
                              <span className="gary-radar-node-name">{node.name}</span>
                              {node.language && (
                                <span className="gary-lang-tag">{node.language}</span>
                              )}
                              {node.is_dir && (
                                <span className="gary-muted">
                                  ({node.file_count}f)
                                </span>
                              )}
                            </button>
                          </div>
                        </td>

                        <td className="gary-num-col">{node.fan_in}</td>
                        <td className="gary-num-col">{node.fan_out}</td>

                        <td>
                          {node.active_touches > 0 ? (
                            <div className="gary-chip-list">
                              {node.touching_tasks.map((taskId) => (
                                <span key={taskId} className="gary-task-id-mini">
                                  {taskId}
                                </span>
                              ))}
                            </div>
                          ) : (
                            <span className="gary-muted">—</span>
                          )}
                        </td>

                        <td>
                          <div className="gary-radar-status-badges">
                            {node.collision && (
                              <span
                                className={`gary-badge gary-badge--collision-${node.collision}`}
                              >
                                {node.collision}
                              </span>
                            )}
                            {node.lock && (
                              <span
                                className={`gary-badge gary-badge--lock gary-badge--locked-by-${node.lock.locked_by}`}
                                title={node.lock.reason}
                              >
                                {node.lock.locked_by}
                                {node.lock.task_id ? `:${node.lock.task_id}` : ""}
                              </span>
                            )}
                            {!node.collision && !node.lock && (
                              <span className="gary-muted">clear</span>
                            )}
                          </div>
                        </td>

                        <td>
                          <button
                            type="button"
                            className={`gary-btn gary-btn--xs ${
                              node.lock ? "gary-btn--danger-ghost" : "gary-btn--ghost"
                            }`}
                            onClick={() => void handleToggleLock(node)}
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
              placeholder="Jump to file path or symbol name..."
              value={customTargetInput}
              onChange={(e) => setCustomTargetInput(e.target.value)}
              aria-label="Query graph target"
            />
            <button type="submit" className="gary-btn gary-btn--secondary">
              Explore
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
    </section>
  );
}

export default RadarView;
