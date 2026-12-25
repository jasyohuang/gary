import { useLayoutEffect, useMemo, useRef, useState } from "react";
import type { EdgeNodeRefDto, GraphSliceDto, LockDto } from "../types/gary";

export interface GraphExplorerProps {
  slice: GraphSliceDto | null;
  loading?: boolean;
  onSelectTarget: (target: string, depth?: number) => void;
  depth: 1 | 2;
  onDepthChange: (d: 1 | 2) => void;
}

type RelationKind =
  | "caller"
  | "callee"
  | "import"
  | "imported_by"
  | "hop2_caller"
  | "hop2_callee"
  | "hop2_imported_by";

interface GraphNode {
  id: string;
  label: string;
  sublabel: string;
  file: string;
  symbol: string;
  line: number;
  relation: RelationKind;
  clickTarget: string;
  column: number;
  x: number;
  y: number;
  lockedBy: LockDto | null;
}

interface GraphEdge {
  id: string;
  fromId: string;
  toId: string;
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  relation: RelationKind;
  dashed: boolean;
}

const NODE_WIDTH = 196;
const NODE_HEIGHT = 50;
const NODE_GAP_Y = 14;
const PADDING_X = 32;
const PADDING_Y = 36;

function truncateLabel(text: string, maxLen: number): string {
  if (text.length <= maxLen) return text;
  if (maxLen <= 3) return text.slice(0, maxLen);
  return `${text.slice(0, maxLen - 1)}…`;
}

function basename(path: string): string {
  const parts = path.split("/");
  return parts[parts.length - 1] || path;
}

function findMatchingLock(file: string, locks: LockDto[]): LockDto | null {
  if (!file) return null;
  for (const lock of locks) {
    if (
      file === lock.module_path ||
      file.startsWith(`${lock.module_path}/`) ||
      file.endsWith(`/${lock.module_path}`)
    ) {
      return lock;
    }
  }
  return null;
}

function relationDisplay(relation: RelationKind): string {
  switch (relation) {
    case "caller":
      return "caller";
    case "callee":
      return "callee";
    case "import":
      return "imports";
    case "imported_by":
      return "imported by";
    case "hop2_caller":
      return "2-hop caller";
    case "hop2_callee":
      return "2-hop callee";
    case "hop2_imported_by":
      return "2-hop importer";
  }
}

function makeEdgeNodes(
  refs: EdgeNodeRefDto[],
  relation: RelationKind,
  column: number,
  locks: LockDto[],
  seenKeys: Set<string>,
): Omit<GraphNode, "x" | "y">[] {
  const result: Omit<GraphNode, "x" | "y">[] = [];
  for (const ref of refs) {
    const key = `${relation}:${ref.file}:${ref.symbol}:${ref.line}`;
    if (seenKeys.has(key)) continue;
    seenKeys.add(key);

    const isImportRel =
      relation === "import" ||
      relation === "imported_by" ||
      relation === "hop2_imported_by";
    const displayTitle = ref.symbol || basename(ref.file) || "(unknown)";
    const clickTarget = isImportRel
      ? ref.file || ref.symbol
      : ref.symbol || ref.file;

    result.push({
      id: key,
      label: displayTitle,
      sublabel: `${basename(ref.file)}${ref.line > 0 ? `:${ref.line}` : ""}`,
      file: ref.file,
      symbol: ref.symbol,
      line: ref.line,
      relation,
      clickTarget,
      column,
      lockedBy: findMatchingLock(ref.file, locks),
    });
  }
  return result;
}

export function GraphExplorer({
  slice,
  loading = false,
  onSelectTarget,
  depth,
  onDepthChange,
}: GraphExplorerProps) {
  const [hoveredNodeId, setHoveredNodeId] = useState<string | null>(null);
  const [history, setHistory] = useState<string[]>([]);

  const handleNavigate = (target: string) => {
    if (!target) return;
    if (slice?.target && slice.target !== target) {
      setHistory((prev) => [...prev.slice(-14), slice.target]);
    }
    onSelectTarget(target, depth);
  };

  const handleBack = () => {
    if (history.length === 0) return;
    const prevTarget = history[history.length - 1];
    setHistory((prev) => prev.slice(0, -1));
    onSelectTarget(prevTarget, depth);
  };

  // The selected file sits in the middle, so start there when the chart is taller than its box.
  const canvasRef = useRef<HTMLDivElement | null>(null);
  useLayoutEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas || loading) return;
    canvas.scrollTop = (canvas.scrollHeight - canvas.clientHeight) / 2;
    canvas.scrollLeft = (canvas.scrollWidth - canvas.clientWidth) / 2;
  }, [slice, loading]);

  const layout = useMemo(() => {
    if (!slice) {
      return {
        nodes: [] as GraphNode[],
        edges: [] as GraphEdge[],
        centerNode: null as {
          id: string;
          label: string;
          x: number;
          y: number;
          lockedBy: LockDto | null;
        } | null,
        width: 820,
        height: 420,
      };
    }

    const seen = new Set<string>();
    const hasHop2 =
      depth === 2 &&
      Boolean(
        slice.hop2 &&
          (slice.hop2.callers.length > 0 ||
            slice.hop2.callees.length > 0 ||
            slice.hop2.imported_by.length > 0),
      );

    // Column indices depend on whether 2-hop outer columns are active
    const colHop2Left = 0;
    const colLeft = hasHop2 ? 1 : 0;
    const colCenter = hasHop2 ? 2 : 1;
    const colRight = hasHop2 ? 3 : 2;
    const colHop2Right = 4;
    const totalColumns = hasHop2 ? 5 : 3;

    const columnBuckets: Array<Array<Omit<GraphNode, "x" | "y">>> = Array.from(
      { length: totalColumns },
      () => [],
    );

    if (hasHop2 && slice.hop2) {
      columnBuckets[colHop2Left].push(
        ...makeEdgeNodes(
          slice.hop2.callers,
          "hop2_caller",
          colHop2Left,
          slice.locks,
          seen,
        ),
        ...makeEdgeNodes(
          slice.hop2.imported_by,
          "hop2_imported_by",
          colHop2Left,
          slice.locks,
          seen,
        ),
      );
    }

    columnBuckets[colLeft].push(
      ...makeEdgeNodes(slice.callers, "caller", colLeft, slice.locks, seen),
      ...makeEdgeNodes(
        slice.imported_by,
        "imported_by",
        colLeft,
        slice.locks,
        seen,
      ),
    );

    columnBuckets[colRight].push(
      ...makeEdgeNodes(slice.callees, "callee", colRight, slice.locks, seen),
      ...makeEdgeNodes(slice.imports, "import", colRight, slice.locks, seen),
    );

    if (hasHop2 && slice.hop2) {
      columnBuckets[colHop2Right].push(
        ...makeEdgeNodes(
          slice.hop2.callees,
          "hop2_callee",
          colHop2Right,
          slice.locks,
          seen,
        ),
      );
    }

    const maxRows = Math.max(
      1,
      ...columnBuckets.map((bucket) => bucket.length),
    );
    const colGapX = hasHop2 ? 236 : 270;
    const width = PADDING_X * 2 + (totalColumns - 1) * colGapX + NODE_WIDTH;
    const contentHeight = maxRows * NODE_HEIGHT + Math.max(0, maxRows - 1) * NODE_GAP_Y;
    const height = Math.max(360, PADDING_Y * 2 + contentHeight);
    const centerY = height / 2 - NODE_HEIGHT / 2;

    const centerNode = {
      id: "__center__",
      label: slice.target,
      x: PADDING_X + colCenter * colGapX,
      y: centerY,
      lockedBy: findMatchingLock(slice.target, slice.locks),
    };

    const positionedNodes: GraphNode[] = [];
    for (let col = 0; col < totalColumns; col++) {
      if (col === colCenter) continue;
      const bucket = columnBuckets[col];
      const bucketHeight =
        bucket.length * NODE_HEIGHT + Math.max(0, bucket.length - 1) * NODE_GAP_Y;
      const startY = (height - bucketHeight) / 2;
      const x = PADDING_X + col * colGapX;

      bucket.forEach((item, idx) => {
        positionedNodes.push({
          ...item,
          x,
          y: startY + idx * (NODE_HEIGHT + NODE_GAP_Y),
        });
      });
    }

    const edges: GraphEdge[] = [];
    const leftHop1 = positionedNodes.filter((n) => n.column === colLeft);
    const rightHop1 = positionedNodes.filter((n) => n.column === colRight);

    for (const node of positionedNodes) {
      if (node.relation === "caller" || node.relation === "imported_by") {
        edges.push({
          id: `edge:${node.id}->center`,
          fromId: node.id,
          toId: centerNode.id,
          x1: node.x + NODE_WIDTH,
          y1: node.y + NODE_HEIGHT / 2,
          x2: centerNode.x,
          y2: centerNode.y + NODE_HEIGHT / 2,
          relation: node.relation,
          dashed: node.relation === "imported_by",
        });
      } else if (node.relation === "callee" || node.relation === "import") {
        edges.push({
          id: `edge:center->${node.id}`,
          fromId: centerNode.id,
          toId: node.id,
          x1: centerNode.x + NODE_WIDTH,
          y1: centerNode.y + NODE_HEIGHT / 2,
          x2: node.x,
          y2: node.y + NODE_HEIGHT / 2,
          relation: node.relation,
          dashed: node.relation === "import",
        });
      } else if (
        node.relation === "hop2_caller" ||
        node.relation === "hop2_imported_by"
      ) {
        const anchor =
          leftHop1.find((h) =>
            node.relation === "hop2_imported_by"
              ? h.relation === "imported_by"
              : h.relation === "caller",
          ) ??
          leftHop1[0] ??
          null;
        const targetX = anchor ? anchor.x : centerNode.x;
        const targetY = anchor
          ? anchor.y + NODE_HEIGHT / 2
          : centerNode.y + NODE_HEIGHT / 2;
        edges.push({
          id: `edge:${node.id}->hop1`,
          fromId: node.id,
          toId: anchor ? anchor.id : centerNode.id,
          x1: node.x + NODE_WIDTH,
          y1: node.y + NODE_HEIGHT / 2,
          x2: targetX,
          y2: targetY,
          relation: node.relation,
          dashed: true,
        });
      } else if (node.relation === "hop2_callee") {
        const anchor =
          rightHop1.find((h) => h.relation === "callee") ?? rightHop1[0] ?? null;
        const sourceX = anchor
          ? anchor.x + NODE_WIDTH
          : centerNode.x + NODE_WIDTH;
        const sourceY = anchor
          ? anchor.y + NODE_HEIGHT / 2
          : centerNode.y + NODE_HEIGHT / 2;
        edges.push({
          id: `edge:hop1->${node.id}`,
          fromId: anchor ? anchor.id : centerNode.id,
          toId: node.id,
          x1: sourceX,
          y1: sourceY,
          x2: node.x,
          y2: node.y + NODE_HEIGHT / 2,
          relation: node.relation,
          dashed: true,
        });
      }
    }

    return {
      nodes: positionedNodes,
      edges,
      centerNode,
      width,
      height,
    };
  }, [slice, depth]);

  const hoveredNode = useMemo(
    () => layout.nodes.find((n) => n.id === hoveredNodeId) ?? null,
    [layout.nodes, hoveredNodeId],
  );

  return (
    <div className="gary-graph-explorer" aria-label="Connections">
      <div className="gary-graph-explorer__header">
        <div className="gary-graph-explorer__title-group">
          <h3 className="gary-graph-explorer__title">Connections</h3>
          {history.length > 0 && (
            <button
              type="button"
              className="gary-btn gary-btn--xs gary-btn--ghost"
              onClick={handleBack}
            >
              ← Back ({basename(history[history.length - 1])})
            </button>
          )}
          {slice && (
            <code className="gary-code-inline gary-graph-target" title={slice.target}>
              {slice.target}
            </code>
          )}
        </div>

        <div className="gary-graph-explorer__controls">
          {slice && (
            <div className="gary-graph-metrics">
              <span className="gary-metric-pill">
                Used by <strong>{slice.coupling.fan_in}</strong>
              </span>
              <span className="gary-metric-pill">
                Uses <strong>{slice.coupling.fan_out}</strong>
              </span>
              {slice.locks.length > 0 && (
                <span className="gary-badge gary-badge--lock">
                  {slice.locks.length} lock{slice.locks.length === 1 ? "" : "s"}
                </span>
              )}
              {slice.truncated && (
                <span className="gary-badge gary-badge--amber">Showing part</span>
              )}
            </div>
          )}

          <div className="gary-segmented-control" role="group" aria-label="Graph depth">
            <button
              type="button"
              className={`gary-segmented-btn${
                depth === 1 ? " gary-segmented-btn--active" : ""
              }`}
              onClick={() => onDepthChange(1)}
            >
              Direct
            </button>
            <button
              type="button"
              className={`gary-segmented-btn${
                depth === 2 ? " gary-segmented-btn--active" : ""
              }`}
              onClick={() => onDepthChange(2)}
            >
              Two steps
            </button>
          </div>
        </div>
      </div>

      {slice && slice.matches.length > 0 && (
        <div className="gary-graph-matches">
          <span className="gary-graph-matches__label">Symbols:</span>
          <div className="gary-chip-list">
            {slice.matches.slice(0, 12).map((m) => (
              <button
                key={`${m.file}:${m.symbol}:${m.start_line}`}
                type="button"
                className="gary-symbol-chip"
                onClick={() => handleNavigate(m.symbol || m.file)}
                title={`${m.kind} in ${m.file}:${m.start_line}-${m.end_line}`}
              >
                <span className="gary-symbol-chip__kind">{m.kind}</span>
                <span>{m.symbol}</span>
              </button>
            ))}
          </div>
        </div>
      )}

      {slice && slice.locks.length > 0 && (
        <div className="gary-graph-locks">
          {slice.locks.map((lk) => (
            <span key={lk.lock_id} className="gary-lock-banner">
              Locked: <code>{lk.module_path}</code> by {lk.locked_by}
              {lk.task_id ? ` (${lk.task_id})` : ""} — {lk.reason}
            </span>
          ))}
        </div>
      )}

      <div className="gary-graph-canvas-wrap" ref={canvasRef}>
        {loading ? (
          <div className="gary-graph-state gary-graph-state--loading">
            Looking up connections...
          </div>
        ) : !slice ? (
          <div className="gary-graph-state gary-graph-state--empty">
            Pick a file to see what uses it and what it uses.
          </div>
        ) : layout.nodes.length === 0 ? (
          <div className="gary-graph-state gary-graph-state--empty">
            <p>
              Nothing in this project uses, or is used by,{" "}
              <code className="gary-code-inline">{slice.target}</code>.
            </p>
          </div>
        ) : (
          <svg
            className="gary-graph-svg"
            viewBox={`0 0 ${layout.width} ${layout.height}`}
            width={layout.width}
            height={layout.height}
            role="img"
            aria-label={`Connections of ${slice.target}`}
          >
            <defs>
              <marker
                id="gary-graph-arrow"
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

            <g className="gary-graph-edges">
              {layout.edges.map((edge) => {
                const dx = Math.max(36, Math.abs(edge.x2 - edge.x1) * 0.45);
                const path = `M ${edge.x1} ${edge.y1} C ${edge.x1 + dx} ${edge.y1}, ${
                  edge.x2 - dx
                } ${edge.y2}, ${edge.x2} ${edge.y2}`;
                const isActive =
                  hoveredNodeId !== null &&
                  (edge.fromId === hoveredNodeId || edge.toId === hoveredNodeId);

                return (
                  <path
                    key={edge.id}
                    d={path}
                    fill="none"
                    strokeDasharray={edge.dashed ? "5 4" : undefined}
                    className={`gary-graph-edge gary-graph-edge--${edge.relation}${
                      isActive ? " gary-graph-edge--active" : ""
                    }`}
                    markerEnd="url(#gary-graph-arrow)"
                  />
                );
              })}
            </g>

            {layout.centerNode && (
              <g
                className="gary-graph-node gary-graph-node--center"
                transform={`translate(${layout.centerNode.x}, ${layout.centerNode.y})`}
              >
                <title>{layout.centerNode.label}</title>
                <rect
                  width={NODE_WIDTH}
                  height={NODE_HEIGHT}
                  rx={8}
                  ry={8}
                  className="gary-graph-node__box"
                />
                <text x={12} y={21} className="gary-graph-node__label">
                  {truncateLabel(basename(layout.centerNode.label), 22)}
                </text>
                <text x={12} y={38} className="gary-graph-node__sublabel">
                  {layout.centerNode.lockedBy
                    ? `Target · Locked (${layout.centerNode.lockedBy.locked_by})`
                    : "Selected"}
                </text>
              </g>
            )}

            <g className="gary-graph-nodes">
              {layout.nodes.map((node) => {
                const isHovered = hoveredNodeId === node.id;
                return (
                  <g
                    key={node.id}
                    className={`gary-graph-node gary-graph-node--${node.relation}${
                      isHovered ? " gary-graph-node--hovered" : ""
                    }${node.lockedBy ? " gary-graph-node--locked" : ""}`}
                    transform={`translate(${node.x}, ${node.y})`}
                    role="button"
                    tabIndex={0}
                    aria-label={`Show connections of ${node.label} (${relationDisplay(
                      node.relation,
                    )})`}
                    onClick={() => handleNavigate(node.clickTarget)}
                    onMouseEnter={() => setHoveredNodeId(node.id)}
                    onMouseLeave={() =>
                      setHoveredNodeId((curr) => (curr === node.id ? null : curr))
                    }
                    onKeyDown={(e) => {
                      if (e.key === "Enter" || e.key === " ") {
                        e.preventDefault();
                        handleNavigate(node.clickTarget);
                      }
                    }}
                  >
                    <title>{`${relationDisplay(node.relation)}: ${node.label}\n${
                      node.file
                    }${node.line > 0 ? `:${node.line}` : ""}`}</title>
                    <rect
                      width={NODE_WIDTH}
                      height={NODE_HEIGHT}
                      rx={8}
                      ry={8}
                      className="gary-graph-node__box"
                    />
                    <text x={10} y={20} className="gary-graph-node__label">
                      {truncateLabel(node.label, 22)}
                    </text>
                    <text x={10} y={37} className="gary-graph-node__sublabel">
                      {truncateLabel(
                        `${relationDisplay(node.relation)} · ${node.sublabel}`,
                        28,
                      )}
                    </text>
                    {node.lockedBy && (
                      <circle
                        cx={NODE_WIDTH - 12}
                        cy={14}
                        r={4}
                        className="gary-graph-node__lock-dot"
                      />
                    )}
                  </g>
                );
              })}
            </g>
          </svg>
        )}
      </div>

      <div className="gary-graph-explorer__footer">
        <div className="gary-graph-legend">
          <span className="gary-legend-item gary-legend-item--caller">Uses this</span>
          <span className="gary-legend-item gary-legend-item--callee">Used by this</span>
          <span className="gary-legend-item gary-legend-item--import">
            Imports / Imported By
          </span>
          {depth === 2 && (
            <span className="gary-legend-item gary-legend-item--hop2">2-Hop</span>
          )}
        </div>

        {hoveredNode ? (
          <div className="gary-graph-hover-info">
            <span className="gary-badge">{relationDisplay(hoveredNode.relation)}</span>
            <strong>{hoveredNode.symbol || basename(hoveredNode.file)}</strong>
            <code className="gary-code-inline">
              {hoveredNode.file}
              {hoveredNode.line > 0 ? `:${hoveredNode.line}` : ""}
            </code>
            <span className="gary-muted">Click node to recenter</span>
          </div>
        ) : (
          <span className="gary-muted">Click a box to see its connections</span>
        )}
      </div>
    </div>
  );
}

export default GraphExplorer;
