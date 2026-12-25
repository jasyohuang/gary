import React, { useEffect, useMemo, useRef, useState } from "react";
import { plural } from "../lib/tasks";
import type { DiffFileDto, DiffHunkDto, DiffLineDto, DiffPayloadDto } from "../types/gary";

export interface DiffViewerProps {
  diff: DiffPayloadDto | null;
  loading?: boolean;
  viewMode?: "unified" | "split";
  onViewModeChange?: (mode: "unified" | "split") => void;
}

interface HunkAnchor {
  id: string;
  filePath: string;
  hunkIndex: number;
  header: string;
}

type SplitRow =
  | { kind: "meta"; line: DiffLineDto }
  | { kind: "pair"; left: DiffLineDto | null; right: DiffLineDto | null };

const SYNTAX_TOKEN_RE =
  /(\/\/.*$|\/\*.*?\*\/|"(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|`(?:\\.|[^`\\])*`|\b(?:import|export|from|function|const|let|var|return|if|else|for|while|switch|case|break|type|interface|extends|implements|async|await|try|catch|throw|new|pub|fn|struct|enum|impl|trait|use|mod|crate|match|let|mut|ref|self|Self|true|false|null|undefined|None|Some|Ok|Err)\b|\b\d+(?:\.\d+)?\b)/g;

function highlightCodeLine(content: string): React.ReactNode {
  if (!content) return "\u00a0";
  const parts: React.ReactNode[] = [];
  let lastIndex = 0;
  SYNTAX_TOKEN_RE.lastIndex = 0;

  let match: RegExpExecArray | null = SYNTAX_TOKEN_RE.exec(content);
  let keyIdx = 0;

  while (match !== null) {
    if (match.index > lastIndex) {
      parts.push(content.slice(lastIndex, match.index));
    }
    const token = match[0];
    let tokenClass = "gary-tok-keyword";
    if (token.startsWith("//") || token.startsWith("/*")) {
      tokenClass = "gary-tok-comment";
    } else if (
      token.startsWith('"') ||
      token.startsWith("'") ||
      token.startsWith("`")
    ) {
      tokenClass = "gary-tok-string";
    } else if (/^\d/.test(token)) {
      tokenClass = "gary-tok-number";
    }
    parts.push(
      <span key={keyIdx++} className={tokenClass}>
        {token}
      </span>,
    );
    lastIndex = match.index + token.length;
    match = SYNTAX_TOKEN_RE.exec(content);
  }

  if (lastIndex < content.length) {
    parts.push(content.slice(lastIndex));
  }
  return parts.length > 0 ? parts : content;
}

function buildSplitRows(hunk: DiffHunkDto): SplitRow[] {
  const rows: SplitRow[] = [];
  const lines = hunk.lines;
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    if (line.kind === "hunk" || line.kind === "header") {
      rows.push({ kind: "meta", line });
      i++;
      continue;
    }

    if (line.kind === "context") {
      rows.push({ kind: "pair", left: line, right: line });
      i++;
      continue;
    }

    const removes: DiffLineDto[] = [];
    const adds: DiffLineDto[] = [];

    while (i < lines.length && lines[i].kind === "remove") {
      removes.push(lines[i]);
      i++;
    }
    while (i < lines.length && lines[i].kind === "add") {
      adds.push(lines[i]);
      i++;
    }

    const maxLen = Math.max(removes.length, adds.length);
    for (let k = 0; k < maxLen; k++) {
      rows.push({
        kind: "pair",
        left: removes[k] ?? null,
        right: adds[k] ?? null,
      });
    }
  }

  return rows;
}

function lineMarker(kind: DiffLineDto["kind"]): string {
  switch (kind) {
    case "add":
      return "+";
    case "remove":
      return "-";
    case "hunk":
      return "@@";
    case "header":
      return "#";
    default:
      return " ";
  }
}

export function DiffViewer({
  diff,
  loading = false,
  viewMode,
  onViewModeChange,
}: DiffViewerProps) {
  const [internalMode, setInternalMode] = useState<"unified" | "split">("unified");
  const activeMode = viewMode ?? internalMode;

  const [collapsedFiles, setCollapsedFiles] = useState<Set<string>>(new Set());
  const [activeHunkIdx, setActiveHunkIdx] = useState(0);

  const hunkRefs = useRef<Map<string, HTMLElement>>(new Map());
  const fileRefs = useRef<Map<string, HTMLElement>>(new Map());

  const handleModeChange = (next: "unified" | "split") => {
    if (onViewModeChange) {
      onViewModeChange(next);
    } else {
      setInternalMode(next);
    }
  };

  const hunkAnchors = useMemo<HunkAnchor[]>(() => {
    if (!diff) return [];
    const list: HunkAnchor[] = [];
    for (const file of diff.files) {
      file.hunks.forEach((hunk, hunkIndex) => {
        list.push({
          id: `${file.path}::hunk-${hunkIndex}`,
          filePath: file.path,
          hunkIndex,
          header: hunk.header,
        });
      });
    }
    return list;
  }, [diff]);

  useEffect(() => {
    setCollapsedFiles(new Set());
    setActiveHunkIdx(0);
  }, [diff?.task_id, diff?.raw_diff]);

  const jumpToHunk = (index: number) => {
    if (hunkAnchors.length === 0) return;
    const bounded = ((index % hunkAnchors.length) + hunkAnchors.length) % hunkAnchors.length;
    setActiveHunkIdx(bounded);
    const target = hunkAnchors[bounded];
    setCollapsedFiles((prev) => {
      if (!prev.has(target.filePath)) return prev;
      const next = new Set(prev);
      next.delete(target.filePath);
      return next;
    });
    window.requestAnimationFrame(() => {
      const el = hunkRefs.current.get(target.id);
      el?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  };

  const jumpToFile = (filePath: string) => {
    setCollapsedFiles((prev) => {
      if (!prev.has(filePath)) return prev;
      const next = new Set(prev);
      next.delete(filePath);
      return next;
    });
    window.requestAnimationFrame(() => {
      const el = fileRefs.current.get(filePath);
      el?.scrollIntoView({ behavior: "smooth", block: "start" });
    });
  };

  const toggleFileCollapsed = (filePath: string) => {
    setCollapsedFiles((prev) => {
      const next = new Set(prev);
      if (next.has(filePath)) {
        next.delete(filePath);
      } else {
        next.add(filePath);
      }
      return next;
    });
  };

  if (loading) {
    return (
      <div className="gary-diff-viewer gary-diff-viewer--loading">
        <div className="gary-empty-state">Loading branch diff...</div>
      </div>
    );
  }

  if (!diff) {
    return (
      <div className="gary-diff-viewer gary-diff-viewer--empty">
        <div className="gary-empty-state">
          Select a task in the review queue to inspect its git diff.
        </div>
      </div>
    );
  }

  return (
    <div className="gary-diff-viewer" aria-label={`Diff viewer for ${diff.task_id}`}>
      <div className="gary-diff-header">
        <div className="gary-diff-header__info">
          <div className="gary-diff-header__branch">
            <span className="gary-task-id">{diff.task_id}</span>
            <code className="gary-code-inline">
              {diff.branch_name ?? "working-tree"} → {diff.base_branch}
            </code>
          </div>
          <div className="gary-diff-stats">
            <span className="gary-stat-pill">{plural(diff.files_changed, "file")}</span>
            <span className="gary-stat-pill gary-stat-pill--add">
              +{diff.insertions}
            </span>
            <span className="gary-stat-pill gary-stat-pill--remove">
              -{diff.deletions}
            </span>
          </div>
        </div>

        <div className="gary-diff-header__controls">
          {hunkAnchors.length > 0 && (
            <div className="gary-hunk-nav" role="group" aria-label="Hunk navigation">
              <button
                type="button"
                className="gary-btn gary-btn--xs gary-btn--ghost"
                onClick={() => jumpToHunk(activeHunkIdx - 1)}
              >
                ↑ Prev Hunk
              </button>
              <span className="gary-hunk-nav__counter">
                Hunk {activeHunkIdx + 1} / {hunkAnchors.length}
              </span>
              <button
                type="button"
                className="gary-btn gary-btn--xs gary-btn--ghost"
                onClick={() => jumpToHunk(activeHunkIdx + 1)}
              >
                ↓ Next Hunk
              </button>
            </div>
          )}

          <div className="gary-segmented-control" role="group" aria-label="Diff view mode">
            <button
              type="button"
              className={`gary-segmented-btn${
                activeMode === "unified" ? " gary-segmented-btn--active" : ""
              }`}
              onClick={() => handleModeChange("unified")}
            >
              Unified
            </button>
            <button
              type="button"
              className={`gary-segmented-btn${
                activeMode === "split" ? " gary-segmented-btn--active" : ""
              }`}
              onClick={() => handleModeChange("split")}
            >
              Split
            </button>
          </div>
        </div>
      </div>

      {diff.lock_violations.length > 0 && (
        <div className="gary-alert gary-alert--red gary-diff-lock-warning" role="alert">
          <strong>Module Lock Violations Detected ({diff.lock_violations.length}):</strong>
          <ul className="gary-lock-violation-list">
            {diff.lock_violations.map((path) => (
              <li key={path}>
                <code className="gary-code-inline">{path}</code>
              </li>
            ))}
          </ul>
        </div>
      )}

      {diff.diff_summary && (
        <div className="gary-diff-summary-bar">{diff.diff_summary}</div>
      )}

      {diff.files.length > 0 && (
        <div className="gary-diff-file-index" aria-label="Changed files">
          {diff.files.map((file) => (
            <button
              key={file.path}
              type="button"
              className={`gary-diff-file-pill gary-diff-file-pill--${file.status}`}
              onClick={() => jumpToFile(file.path)}
              title={`${file.status}: ${file.path}`}
            >
              <span className="gary-diff-file-pill__status">{file.status[0]?.toUpperCase()}</span>
              <span className="gary-diff-file-pill__path">{file.path}</span>
              <span className="gary-diff-file-pill__add">+{file.additions}</span>
              <span className="gary-diff-file-pill__del">-{file.deletions}</span>
            </button>
          ))}
        </div>
      )}

      <div className="gary-diff-files">
        {diff.files.length === 0 ? (
          diff.raw_diff ? (
            <pre className="gary-code-block gary-raw-diff">{diff.raw_diff}</pre>
          ) : (
            <div className="gary-empty-state">No file changes in this diff payload.</div>
          )
        ) : (
          diff.files.map((file: DiffFileDto) => {
            const isCollapsed = collapsedFiles.has(file.path);
            const isViolation = diff.lock_violations.some(
              (v) => file.path === v || file.path.startsWith(`${v}/`),
            );

            return (
              <article
                key={file.path}
                ref={(el) => {
                  if (el) fileRefs.current.set(file.path, el);
                  else fileRefs.current.delete(file.path);
                }}
                className={`gary-diff-file${
                  isViolation ? " gary-diff-file--violation" : ""
                }`}
              >
                <header className="gary-diff-file__header">
                  <button
                    type="button"
                    className="gary-diff-file__toggle"
                    onClick={() => toggleFileCollapsed(file.path)}
                    aria-expanded={!isCollapsed}
                  >
                    <span>{isCollapsed ? "▸" : "▾"}</span>
                    <span className={`gary-badge gary-badge--diff-${file.status}`}>
                      {file.status}
                    </span>
                    <code className="gary-diff-file__path">{file.path}</code>
                    {isViolation && (
                      <span className="gary-badge gary-badge--red">LOCK VIOLATION</span>
                    )}
                  </button>

                  <div className="gary-diff-file__meta">
                    <div className="gary-diff-file__hunk-chips">
                      {file.hunks.map((hunk, hIdx) => {
                        const anchorId = `${file.path}::hunk-${hIdx}`;
                        const globalIdx = hunkAnchors.findIndex((a) => a.id === anchorId);
                        return (
                          <button
                            key={anchorId}
                            type="button"
                            className={`gary-hunk-chip${
                              globalIdx === activeHunkIdx ? " gary-hunk-chip--active" : ""
                            }`}
                            onClick={() => globalIdx >= 0 && jumpToHunk(globalIdx)}
                            title={hunk.header}
                          >
                            H{hIdx + 1}
                          </button>
                        );
                      })}
                    </div>
                    <span className="gary-diff-stat-add">+{file.additions}</span>
                    <span className="gary-diff-stat-del">-{file.deletions}</span>
                  </div>
                </header>

                {!isCollapsed && (
                  <div className="gary-diff-file__body">
                    {file.hunks.length === 0 ? (
                      <div className="gary-column-empty">
                        Binary or metadata-only change (no text hunks)
                      </div>
                    ) : (
                      file.hunks.map((hunk, hunkIdx) => {
                        const anchorId = `${file.path}::hunk-${hunkIdx}`;
                        return (
                          <div
                            key={anchorId}
                            ref={(el) => {
                              if (el) hunkRefs.current.set(anchorId, el);
                              else hunkRefs.current.delete(anchorId);
                            }}
                            className="gary-diff-hunk"
                          >
                            <div className="gary-diff-hunk__header">
                              <code>{hunk.header}</code>
                            </div>

                            {activeMode === "unified" ? (
                              <table className="gary-diff-table gary-diff-table--unified">
                                <tbody>
                                  {hunk.lines.map((line, lIdx) => (
                                    <tr
                                      key={lIdx}
                                      className={`gary-diff-line gary-diff-line--${line.kind}`}
                                      data-kind={line.kind}
                                    >
                                      <td className="gary-diff-lineno">
                                        {line.old_line ?? ""}
                                      </td>
                                      <td className="gary-diff-lineno">
                                        {line.new_line ?? ""}
                                      </td>
                                      <td className="gary-diff-marker">
                                        {lineMarker(line.kind)}
                                      </td>
                                      <td className="gary-diff-code">
                                        <code>{highlightCodeLine(line.content)}</code>
                                      </td>
                                    </tr>
                                  ))}
                                </tbody>
                              </table>
                            ) : (
                              <table className="gary-diff-table gary-diff-table--split">
                                <tbody>
                                  {buildSplitRows(hunk).map((row, rIdx) => {
                                    if (row.kind === "meta") {
                                      return (
                                        <tr
                                          key={rIdx}
                                          className={`gary-diff-line gary-diff-line--${row.line.kind}`}
                                          data-kind={row.line.kind}
                                        >
                                          <td colSpan={6} className="gary-diff-code">
                                            <code>{row.line.content}</code>
                                          </td>
                                        </tr>
                                      );
                                    }

                                    const leftKind = row.left?.kind ?? "empty";
                                    const rightKind = row.right?.kind ?? "empty";

                                    return (
                                      <tr key={rIdx} className="gary-diff-split-row">
                                        <td
                                          className={`gary-diff-lineno gary-diff-cell--${leftKind}`}
                                        >
                                          {row.left?.old_line ?? ""}
                                        </td>
                                        <td
                                          className={`gary-diff-marker gary-diff-cell--${leftKind}`}
                                        >
                                          {row.left ? lineMarker(row.left.kind) : ""}
                                        </td>
                                        <td
                                          className={`gary-diff-code gary-diff-cell--${leftKind}`}
                                        >
                                          <code>
                                            {row.left
                                              ? highlightCodeLine(row.left.content)
                                              : "\u00a0"}
                                          </code>
                                        </td>

                                        <td
                                          className={`gary-diff-lineno gary-diff-cell--${rightKind}`}
                                        >
                                          {row.right?.new_line ?? ""}
                                        </td>
                                        <td
                                          className={`gary-diff-marker gary-diff-cell--${rightKind}`}
                                        >
                                          {row.right ? lineMarker(row.right.kind) : ""}
                                        </td>
                                        <td
                                          className={`gary-diff-code gary-diff-cell--${rightKind}`}
                                        >
                                          <code>
                                            {row.right
                                              ? highlightCodeLine(row.right.content)
                                              : "\u00a0"}
                                          </code>
                                        </td>
                                      </tr>
                                    );
                                  })}
                                </tbody>
                              </table>
                            )}
                          </div>
                        );
                      })
                    )}
                  </div>
                )}
              </article>
            );
          })
        )}
      </div>
    </div>
  );
}

export default DiffViewer;
