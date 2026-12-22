import { Fragment, useMemo, useState, type ReactNode } from "react";
import type {
  DesktopSnapshot,
  SessionDto,
  StarterPromptDto,
  TaskDto,
  WaveDto,
} from "../types/gary";
import type { DesktopTab } from "./Sidebar";

export interface PlanViewProps {
  snapshot: DesktopSnapshot;
  onFetchStarterPrompt?: (taskId: string) => Promise<StarterPromptDto>;
  onNavigateTab?: (tab: DesktopTab) => void;
  onInspectTask?: (taskId: string, preferredTab?: "board" | "gate") => void;
  onNotify?: (message: string) => void;
}

type PlanStatusFilter =
  | "all"
  | "in_progress"
  | "review"
  | "ready"
  | "done"
  | "blocked_orphaned";

interface ResolvedWorker {
  label: string;
  model: string;
  client: string | null;
  status: string;
  isLive: boolean;
}

function resolveWorkerForTask(
  task: TaskDto,
  sessionById: Map<string, SessionDto>,
): ResolvedWorker | null {
  if (task.assigned_session_id) {
    const sess = sessionById.get(task.assigned_session_id);
    if (sess) {
      const model = sess.model ?? sess.client_name ?? "worker";
      const client =
        sess.client_name && sess.client_name !== "unknown"
          ? sess.client_name
          : null;
      return {
        label: client ? `${client} · ${model}` : model,
        model,
        client,
        status: sess.status,
        isLive: sess.is_alive && sess.status !== "disconnected",
      };
    }
    return {
      label: `session ${task.assigned_session_id.slice(0, 8)}`,
      model: "assigned",
      client: null,
      status: "assigned",
      isLive: false,
    };
  }

  for (let i = task.attempts.length - 1; i >= 0; i--) {
    const att = task.attempts[i];
    if (att.model || att.session_id) {
      const sess = att.session_id ? sessionById.get(att.session_id) : undefined;
      const model = att.model ?? sess?.model ?? "worker";
      const client =
        sess?.client_name && sess.client_name !== "unknown"
          ? sess.client_name
          : null;
      return {
        label: client ? `${client} · ${model}` : model,
        model,
        client,
        status: att.outcome,
        isLive: false,
      };
    }
  }

  return null;
}

function taskStatusClass(status: string): string {
  switch (status) {
    case "done":
      return "gary-status-pill--done";
    case "in_progress":
      return "gary-status-pill--progress";
    case "review":
      return "gary-status-pill--review";
    case "blocked":
    case "orphaned":
      return "gary-status-pill--alert";
    default:
      return "gary-status-pill--ready";
  }
}

async function copyTextToClipboard(text: string): Promise<boolean> {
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

function buildMastermindKickoffPrompt(snapshot: DesktopSnapshot): string {
  const bpPath = snapshot.blueprint_path ?? "docs/BLUEPRINT.md";
  return [
    `Follow the gary-mastermind skill strictly for repository ${snapshot.repo_root}.`,
    "",
    "1. Call register_session(role=\"mastermind\", model=\"<your-model>\", repo_path=\"" +
      snapshot.repo_root +
      "\") and save session_id.",
    `2. Read ${bpPath} in full to align on architecture, scope, and module boundaries.`,
    "3. Call plan_tasks(...) to decompose the blueprint into non-overlapping waves, tasks, dependencies, and module locks.",
    "4. Post clean Worker Starter Prompts once the task graph is ready.",
  ].join("\n");
}

function buildBrainstormPrompt(snapshot: DesktopSnapshot): string {
  return [
    `Follow the gary-brainstorm skill for repository ${snapshot.repo_root} (${snapshot.project_name}).`,
    "",
    "Interview me on goals, architecture, constraints, and verification criteria, then write a structured docs/BLUEPRINT.md ready for Mastermind task decomposition.",
  ].join("\n");
}

function renderInlineMarkdown(text: string): ReactNode[] {
  const parts = text.split(/(`[^`]+`|\*\*[^*]+\*\*)/g);
  return parts.map((part, idx) => {
    if (part.startsWith("`") && part.endsWith("`") && part.length >= 2) {
      return (
        <code key={idx} className="gary-code-inline">
          {part.slice(1, -1)}
        </code>
      );
    }
    if (part.startsWith("**") && part.endsWith("**") && part.length >= 4) {
      return <strong key={idx}>{part.slice(2, -2)}</strong>;
    }
    return <Fragment key={idx}>{part}</Fragment>;
  });
}

function renderBlueprintMarkdown(content: string): ReactNode[] {
  const lines = content.split(/\r?\n/);
  const blocks: ReactNode[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];
    const trimmed = line.trim();

    if (!trimmed) {
      i++;
      continue;
    }

    if (trimmed.startsWith("```")) {
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith("```")) {
        codeLines.push(lines[i]);
        i++;
      }
      if (i < lines.length) i++;
      blocks.push(
        <pre key={`code-${i}`} className="gary-code-block">
          {codeLines.join("\n")}
        </pre>,
      );
      continue;
    }

    const headingMatch = /^(#{1,4})\s+(.+)$/.exec(trimmed);
    if (headingMatch) {
      const level = headingMatch[1].length;
      const text = headingMatch[2];
      const headingStyle = {
        margin: "8px 0 4px",
        fontSize: level === 1 ? "15px" : level === 2 ? "13.5px" : "12.5px",
        fontWeight: 700,
        color: "var(--gary-text)",
      } as const;
      blocks.push(
        <div key={`h-${i}`} style={headingStyle}>
          {renderInlineMarkdown(text)}
        </div>,
      );
      i++;
      continue;
    }

    if (/^[-*]\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^[-*]\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^[-*]\s+/, ""));
        i++;
      }
      blocks.push(
        <ul key={`ul-${i}`} className="gary-plan-context-list">
          {items.map((item, idx) => (
            <li key={idx}>{renderInlineMarkdown(item)}</li>
          ))}
        </ul>,
      );
      continue;
    }

    if (/^\d+\.\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^\d+\.\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^\d+\.\s+/, ""));
        i++;
      }
      blocks.push(
        <ol key={`ol-${i}`} className="gary-plan-context-list gary-plan-context-list--ordered">
          {items.map((item, idx) => (
            <li key={idx}>{renderInlineMarkdown(item)}</li>
          ))}
        </ol>,
      );
      continue;
    }

    const paraLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !lines[i].trim().startsWith("```") &&
      !/^#{1,4}\s+/.test(lines[i].trim()) &&
      !/^[-*]\s+/.test(lines[i].trim()) &&
      !/^\d+\.\s+/.test(lines[i].trim())
    ) {
      paraLines.push(lines[i].trim());
      i++;
    }
    blocks.push(
      <p
        key={`p-${i}`}
        style={{ margin: "4px 0", fontSize: "12.5px", lineHeight: 1.5, color: "var(--gary-text-secondary)" }}
      >
        {renderInlineMarkdown(paraLines.join(" "))}
      </p>,
    );
  }

  return blocks;
}

export function PlanView({
  snapshot,
  onFetchStarterPrompt,
  onNavigateTab,
  onInspectTask,
  onNotify,
}: PlanViewProps) {
  const [searchQuery, setSearchQuery] = useState("");
  const [statusFilter, setStatusFilter] = useState<PlanStatusFilter>("all");
  const [selectedPlanFilter, setSelectedPlanFilter] = useState<string | null>(null);
  const [expandedTaskId, setExpandedTaskId] = useState<string | null>(null);
  const [copiedTaskId, setCopiedTaskId] = useState<string | null>(null);
  const [copyError, setCopyError] = useState<string | null>(null);
  const [blueprintExpanded, setBlueprintExpanded] = useState(false);
  const [copiedBlueprintAction, setCopiedBlueprintAction] = useState<
    "kickoff" | "brainstorm" | null
  >(null);

  const sessionById = useMemo(() => {
    const map = new Map<string, SessionDto>();
    for (const s of snapshot.sessions) {
      map.set(s.session_id, s);
    }
    return map;
  }, [snapshot.sessions]);

  const effectivePlanKey = useMemo(() => {
    if (selectedPlanFilter === "all") return "all";
    if (
      selectedPlanFilter &&
      snapshot.plans.some((p) => p.plan_id === selectedPlanFilter)
    ) {
      return selectedPlanFilter;
    }
    return snapshot.active_plan_id ?? snapshot.plans[0]?.plan_id ?? "all";
  }, [selectedPlanFilter, snapshot.plans, snapshot.active_plan_id]);

  const selectedPlan = useMemo(
    () =>
      effectivePlanKey === "all"
        ? null
        : snapshot.plans.find((p) => p.plan_id === effectivePlanKey) ?? null,
    [effectivePlanKey, snapshot.plans],
  );

  const scopedTasks = useMemo(() => {
    if (effectivePlanKey === "all") return snapshot.tasks;
    return snapshot.tasks.filter((t) => t.plan_id === effectivePlanKey);
  }, [effectivePlanKey, snapshot.tasks]);

  const taskById = useMemo(() => {
    const map = new Map<string, TaskDto>();
    for (const t of scopedTasks) {
      map.set(t.task_id, t);
    }
    return map;
  }, [scopedTasks]);

  const summary = useMemo(() => {
    const total = scopedTasks.length;
    let done = 0;
    let inProgress = 0;
    let review = 0;
    let ready = 0;
    let blocked = 0;
    let orphaned = 0;

    for (const t of scopedTasks) {
      switch (t.status) {
        case "done":
          done++;
          break;
        case "in_progress":
          inProgress++;
          break;
        case "review":
          review++;
          break;
        case "ready":
          ready++;
          break;
        case "blocked":
          blocked++;
          break;
        case "orphaned":
          orphaned++;
          break;
      }
    }

    const percentDone = total > 0 ? Math.round((done / total) * 100) : 0;
    const donePct = total > 0 ? (done / total) * 100 : 0;
    const reviewPct = total > 0 ? (review / total) * 100 : 0;
    const inProgressPct = total > 0 ? (inProgress / total) * 100 : 0;
    const unstartedCount = ready + blocked + orphaned;
    const unstartedPct = total > 0 ? Math.max(0, 100 - donePct - reviewPct - inProgressPct) : 0;

    return {
      total,
      done,
      inProgress,
      review,
      ready,
      blocked,
      orphaned,
      unstartedCount,
      percentDone,
      donePct,
      reviewPct,
      inProgressPct,
      unstartedPct,
    };
  }, [scopedTasks]);

  const activeWorkers = useMemo(
    () =>
      snapshot.sessions.filter(
        (s) =>
          s.is_alive &&
          s.status !== "disconnected" &&
          (s.role === "worker" || s.current_task_id !== null),
      ),
    [snapshot.sessions],
  );

  const normalizedWaves = useMemo<
    Array<{
      wave: WaveDto;
      tasks: TaskDto[];
      done: number;
      total: number;
      percent: number;
    }>
  >(() => {
    const q = searchQuery.trim().toLowerCase();
    const wavesSource: WaveDto[] = (() => {
      if (effectivePlanKey === "all" && snapshot.waves.length > 0) {
        return snapshot.waves;
      }
      if (scopedTasks.length === 0) return [];
      const inPlan = new Set(scopedTasks.map((t) => t.task_id));
      const depth = new Map<string, number>();
      const visiting = new Set<string>();
      const resolveDepth = (tid: string): number => {
        const cached = depth.get(tid);
        if (cached !== undefined) return cached;
        if (visiting.has(tid)) return 1;
        visiting.add(tid);
        const t = taskById.get(tid);
        let d = 1;
        if (t) {
          for (const dep of t.depends_on) {
            if (inPlan.has(dep)) {
              d = Math.max(d, resolveDepth(dep) + 1);
            }
          }
        }
        visiting.delete(tid);
        depth.set(tid, d);
        return d;
      };
      const grouped = new Map<number, TaskDto[]>();
      for (const t of scopedTasks) {
        const w = resolveDepth(t.task_id);
        const arr = grouped.get(w) ?? [];
        arr.push(t);
        grouped.set(w, arr);
      }
      const waveNums = Array.from(grouped.keys()).sort((a, b) => a - b);
      const maxPar = Math.max(1, snapshot.workflow_config.max_parallel_workers || 1);
      return waveNums.map((wn, idx) => {
        const tasksInWave = (grouped.get(wn) ?? []).sort((a, b) =>
          b.priority !== a.priority
            ? b.priority - a.priority
            : a.task_id.localeCompare(b.task_id),
        );
        return {
          wave_number: wn,
          mode: tasksInWave.length > 1 && maxPar > 1 ? "parallel" : "serial",
          task_ids: tasksInWave.map((t) => t.task_id),
          blocked_by_waves: idx === 0 ? [] : [waveNums[idx - 1]],
        };
      });
    })();

    return wavesSource
      .map((wave) => {
        const allWaveTasks = wave.task_ids
          .map((tid) => taskById.get(tid))
          .filter((t): t is TaskDto => Boolean(t));
        const done = allWaveTasks.filter((t) => t.status === "done").length;
        const total = allWaveTasks.length;
        const percent = total > 0 ? Math.round((done / total) * 100) : 0;

        const filteredTasks = allWaveTasks.filter((t) => {
          if (statusFilter !== "all") {
            if (statusFilter === "blocked_orphaned") {
              if (t.status !== "blocked" && t.status !== "orphaned") return false;
            } else if (t.status !== statusFilter) {
              return false;
            }
          }
          if (!q) return true;
          const worker = resolveWorkerForTask(t, sessionById);
          return (
            t.task_id.toLowerCase().includes(q) ||
            t.title.toLowerCase().includes(q) ||
            t.spec.toLowerCase().includes(q) ||
            t.modules.some((m) => m.toLowerCase().includes(q)) ||
            (worker ? worker.label.toLowerCase().includes(q) : false)
          );
        });

        return { wave, tasks: filteredTasks, done, total, percent };
      })
      .filter(
        (group) =>
          group.tasks.length > 0 || (statusFilter === "all" && !searchQuery.trim()),
      );
  }, [
    effectivePlanKey,
    snapshot.waves,
    snapshot.workflow_config.max_parallel_workers,
    scopedTasks,
    taskById,
    sessionById,
    statusFilter,
    searchQuery,
  ]);

  async function handleCopyStarterPrompt(task: TaskDto) {
    setCopyError(null);
    try {
      let promptText = "";
      if (onFetchStarterPrompt) {
        const dto = await onFetchStarterPrompt(task.task_id);
        promptText = dto.prompt_text;
      } else {
        promptText = [
          `Use the gary-worker skill for repository ${snapshot.repo_root}.`,
          `Task ${task.task_id} (Wave ${task.wave}): ${task.title}`,
          task.spec ? `\nSpec:\n${task.spec}` : "",
          task.acceptance_criteria
            ? `\nAcceptance Criteria:\n${task.acceptance_criteria}`
            : "",
        ]
          .filter(Boolean)
          .join("\n");
      }
      const copied = await copyTextToClipboard(promptText);
      if (!copied) {
        throw new Error("Clipboard access unavailable");
      }
      setCopiedTaskId(task.task_id);
      onNotify?.(`Copied Starter Prompt for ${task.task_id}`);
      window.setTimeout(() => {
        setCopiedTaskId((cur) => (cur === task.task_id ? null : cur));
      }, 2200);
    } catch (err) {
      setCopyError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleCopyBlueprintPrompt(kind: "kickoff" | "brainstorm") {
    setCopyError(null);
    const text =
      kind === "kickoff"
        ? buildMastermindKickoffPrompt(snapshot)
        : buildBrainstormPrompt(snapshot);
    const copied = await copyTextToClipboard(text);
    if (!copied) {
      setCopyError("Clipboard access unavailable.");
      return;
    }
    setCopiedBlueprintAction(kind);
    onNotify?.(
      kind === "kickoff"
        ? "Copied Mastermind Kickoff Prompt"
        : "Copied gary-brainstorm Prompt",
    );
    window.setTimeout(() => {
      setCopiedBlueprintAction((cur) => (cur === kind ? null : cur));
    }, 2200);
  }

  const hasBlueprint = Boolean(snapshot.blueprint_path || snapshot.blueprint_content);
  const blueprintNodes = useMemo(
    () =>
      snapshot.blueprint_content
        ? renderBlueprintMarkdown(snapshot.blueprint_content)
        : null,
    [snapshot.blueprint_content],
  );

  const filterOptions: Array<{ id: PlanStatusFilter; label: string }> = [
    { id: "all", label: `All (${summary.total})` },
    { id: "in_progress", label: `In Progress (${summary.inProgress})` },
    { id: "review", label: `Review (${summary.review})` },
    { id: "ready", label: `Ready (${summary.ready})` },
    { id: "done", label: `Done (${summary.done})` },
    {
      id: "blocked_orphaned",
      label: `Blocked / Orphaned (${summary.blocked + summary.orphaned})`,
    },
  ];

  const doc = snapshot.mastermind_doc;

  return (
    <div className="gary-plan-view">
      {/* 0. Multi-Plan Selector Bar */}
      {snapshot.plans.length > 0 ? (
        <nav className="gary-plan-selector" aria-label="Development plans">
          {snapshot.plans.map((p) => {
            const isSelected = effectivePlanKey === p.plan_id;
            const isComplete = p.status === "completed";
            return (
              <button
                key={p.plan_id}
                type="button"
                aria-pressed={isSelected}
                className={`gary-plan-tab${
                  isSelected ? " gary-plan-tab--active" : ""
                }${isComplete ? " gary-plan-tab--completed" : ""}`}
                onClick={() => {
                  setSelectedPlanFilter(p.plan_id);
                  setExpandedTaskId(null);
                }}
              >
                <span className="gary-plan-tab__id">{p.plan_id}</span>
                <span className="gary-plan-tab__title">{p.title}</span>
                <span
                  className={`gary-plan-tab__status${
                    isComplete ? " gary-plan-tab__status--done" : ""
                  }`}
                >
                  {isComplete ? "Completed" : `${p.percent_done}%`}
                </span>
              </button>
            );
          })}
          {snapshot.plans.length > 1 ? (
            <button
              type="button"
              aria-pressed={effectivePlanKey === "all"}
              className={`gary-plan-tab${
                effectivePlanKey === "all" ? " gary-plan-tab--active" : ""
              }`}
              onClick={() => {
                setSelectedPlanFilter("all");
                setExpandedTaskId(null);
              }}
            >
              <span className="gary-plan-tab__id">All Plans</span>
              <span className="gary-plan-tab__status">
                {snapshot.tasks.length} tasks
              </span>
            </button>
          ) : null}
        </nav>
      ) : null}

      {/* 1. Hero Overview & Overall Build Progress */}
      <section className="gary-card gary-plan-hero" aria-label="Development plan overview">
        <div className="gary-plan-hero__top">
          <div className="gary-plan-hero__headline">
            <div className="gary-plan-hero__eyebrow">
              <span className="gary-badge gary-badge--live gary-tag gary-tag--accent">
                {selectedPlan ? `Plan ${selectedPlan.plan_id}` : "Development Plan"}
              </span>
              {selectedPlan?.status === "completed" ? (
                <span className="gary-pill gary-pill--success">
                  Plan Complete
                </span>
              ) : null}
              <span className="gary-badge gary-tag gary-tag--muted">
                Doc Rev #{doc.revision}
              </span>
              {doc.dispatch_mode ? (
                <span className="gary-badge gary-badge--info gary-tag gary-tag--info">
                  Dispatch: {doc.dispatch_mode}
                </span>
              ) : null}
              {doc.current_phase ? (
                <span className="gary-badge gary-tag gary-tag--phase">
                  {doc.current_phase}
                </span>
              ) : null}
            </div>
            <h2 className="gary-plan-hero__title">
              {selectedPlan
                ? selectedPlan.goal.trim() || selectedPlan.title
                : doc.project_goal.trim() ||
                  `${snapshot.project_name} — Build Roadmap & Progress`}
            </h2>
            {selectedPlan?.status === "completed" ? (
              <p className="gary-plan-hero__arch">
                This plan is 100% complete. Requesting a new feature from the same Mastermind
                will automatically start a separate plan.
              </p>
            ) : doc.architecture_overview.trim() ? (
              <p className="gary-plan-hero__arch">{doc.architecture_overview}</p>
            ) : null}
          </div>

          <div className="gary-plan-pct-callout" aria-label={`${summary.percentDone}% complete`}>
            <span className="gary-plan-pct-callout__value">{summary.percentDone}%</span>
            <span className="gary-plan-pct-callout__label">
              {summary.done} / {summary.total} shipped
            </span>
          </div>
        </div>

        <div
          className="gary-plan-bar gary-plan-progress-track"
          role="progressbar"
          aria-valuenow={summary.percentDone}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-label="Overall task completion percentage"
        >
          {summary.donePct > 0 ? (
            <div
              className="gary-plan-bar__segment gary-plan-bar__segment--done gary-plan-progress-fill gary-plan-progress-fill--done"
              style={{ width: `${summary.donePct}%` }}
              title={`${summary.done} Done (${Math.round(summary.donePct)}%)`}
            />
          ) : null}
          {summary.reviewPct > 0 ? (
            <div
              className="gary-plan-bar__segment gary-plan-bar__segment--review gary-plan-progress-fill"
              style={{
                width: `${summary.reviewPct}%`,
                backgroundColor: "var(--gary-info, #38bdf8)",
              }}
              title={`${summary.review} In Review (${Math.round(summary.reviewPct)}%)`}
            />
          ) : null}
          {summary.inProgressPct > 0 ? (
            <div
              className="gary-plan-bar__segment gary-plan-bar__segment--progress gary-plan-progress-fill gary-plan-progress-fill--active"
              style={{
                width: `${summary.inProgressPct}%`,
                backgroundColor: "var(--gary-warn-strong, #f59e0b)",
              }}
              title={`${summary.inProgress} In Progress (${Math.round(summary.inProgressPct)}%)`}
            />
          ) : null}
          {summary.unstartedPct > 0 ? (
            <div
              className="gary-plan-bar__segment gary-plan-bar__segment--unstarted"
              style={{ width: `${summary.unstartedPct}%`, backgroundColor: "transparent" }}
              title={`${summary.ready} Ready · ${summary.blocked + summary.orphaned} Blocked / Orphaned`}
            />
          ) : null}
        </div>

        <div className="gary-plan-metrics">
          <div className="gary-plan-metric">
            <span className="gary-plan-metric__dot gary-plan-metric__dot--done" />
            <span>
              <strong>{summary.done}</strong> Done
            </span>
          </div>
          <div className="gary-plan-metric">
            <span
              className="gary-plan-metric__dot gary-plan-metric__dot--review"
              style={{ backgroundColor: "var(--gary-info, #38bdf8)" }}
            />
            <span>
              <strong>{summary.review}</strong> In Review
            </span>
          </div>
          <div className="gary-plan-metric">
            <span className="gary-plan-metric__dot gary-plan-metric__dot--active" />
            <span>
              <strong>{summary.inProgress}</strong> In Progress
            </span>
          </div>
          <div className="gary-plan-metric">
            <span className="gary-plan-metric__dot gary-plan-metric__dot--ready" />
            <span>
              <strong>{summary.ready}</strong> Ready
            </span>
          </div>
          <div className="gary-plan-metric">
            <span className="gary-plan-metric__dot gary-plan-metric__dot--alert" />
            <span>
              <strong>{summary.blocked + summary.orphaned}</strong> Blocked / Orphaned
            </span>
          </div>
        </div>

        {doc.decisions.length > 0 || doc.next_steps.length > 0 ? (
          <div className="gary-plan-context-grid">
            {doc.decisions.length > 0 ? (
              <div className="gary-plan-context-card">
                <h3 className="gary-plan-context-card__title">Key Decisions</h3>
                <ul className="gary-plan-context-list">
                  {doc.decisions.slice(0, 4).map((d, i) => (
                    <li key={i}>{d}</li>
                  ))}
                </ul>
              </div>
            ) : null}
            {doc.next_steps.length > 0 ? (
              <div className="gary-plan-context-card">
                <h3 className="gary-plan-context-card__title">Next Steps</h3>
                <ol className="gary-plan-context-list gary-plan-context-list--ordered">
                  {doc.next_steps.slice(0, 4).map((step, i) => (
                    <li key={i}>{step}</li>
                  ))}
                </ol>
              </div>
            ) : null}
          </div>
        ) : null}
      </section>

      {/* 1b. Project Blueprint Drawer / Zero-Task Brainstorm CTA */}
      {hasBlueprint ? (
        <section
          className={`gary-card gary-blueprint-drawer${
            blueprintExpanded ? " gary-blueprint-drawer--expanded" : ""
          }`}
          aria-label="Project Blueprint"
        >
          <div
            className="gary-blueprint-drawer__header"
            style={{
              display: "flex",
              flexWrap: "wrap",
              alignItems: "center",
              justifyContent: "space-between",
              gap: "10px",
            }}
          >
            <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
              <h3 className="gary-card-title" style={{ margin: 0 }}>
                Project Blueprint
              </h3>
              {snapshot.blueprint_path ? (
                <code className="gary-badge gary-code-inline">{snapshot.blueprint_path}</code>
              ) : null}
            </div>

            <div style={{ display: "flex", alignItems: "center", gap: "8px", flexWrap: "wrap" }}>
              <button
                type="button"
                className="gary-btn gary-btn--xs gary-btn--secondary"
                onClick={() => void handleCopyBlueprintPrompt("kickoff")}
              >
                {copiedBlueprintAction === "kickoff"
                  ? "Copied Kickoff Prompt ✓"
                  : "Copy Mastermind Kickoff Prompt"}
              </button>
              <button
                type="button"
                className="gary-btn gary-btn--xs gary-btn--ghost"
                aria-expanded={blueprintExpanded}
                onClick={() => setBlueprintExpanded((prev) => !prev)}
              >
                {blueprintExpanded ? "Hide Preview ▴" : "Preview Blueprint ▾"}
              </button>
            </div>
          </div>

          {blueprintExpanded ? (
            <div
              className="gary-blueprint-drawer__body"
              style={{
                marginTop: "10px",
                paddingTop: "10px",
                borderTop: "1px solid var(--gary-border-subtle)",
                display: "flex",
                flexDirection: "column",
                gap: "6px",
              }}
            >
              {blueprintNodes ? (
                blueprintNodes
              ) : (
                <p className="gary-muted" style={{ margin: 0, fontSize: "12.5px" }}>
                  Blueprint detected at{" "}
                  <code className="gary-code-inline">{snapshot.blueprint_path}</code>, but
                  content preview is empty.
                </p>
              )}
            </div>
          ) : null}
        </section>
      ) : snapshot.tasks.length === 0 ? (
        <section
          className="gary-card gary-blueprint-drawer gary-blueprint-drawer--empty"
          aria-label="Project Kickoff"
        >
          <div
            style={{
              display: "flex",
              flexWrap: "wrap",
              alignItems: "center",
              justifyContent: "space-between",
              gap: "12px",
            }}
          >
            <div>
              <h3 className="gary-card-title" style={{ margin: "0 0 4px" }}>
                No Blueprint or Tasks Yet
              </h3>
              <p className="gary-card-subtitle" style={{ margin: 0 }}>
                Start with <code className="gary-code-inline">gary-brainstorm</code> to
                draft <code className="gary-code-inline">docs/BLUEPRINT.md</code>, then
                kick off Mastermind planning.
              </p>
            </div>
            <button
              type="button"
              className="gary-btn gary-btn--sm gary-btn--primary"
              onClick={() => void handleCopyBlueprintPrompt("brainstorm")}
            >
              {copiedBlueprintAction === "brainstorm"
                ? "Copied Brainstorm Prompt ✓"
                : "Copy gary-brainstorm Prompt"}
            </button>
          </div>
        </section>
      ) : null}

      {/* 2. Who Is Working Right Now */}
      <section className="gary-card gary-plan-workers" aria-label="Active workers">
        <div className="gary-card-header">
          <div>
            <h3 className="gary-card-title">Who Is Building Right Now</h3>
            <p className="gary-card-subtitle">
              Live worker attribution mapped to assigned tasks and worktrees
            </p>
          </div>
          <span className="gary-badge gary-tag gary-tag--muted">
            {activeWorkers.length} live worker{activeWorkers.length === 1 ? "" : "s"}
          </span>
        </div>

        {activeWorkers.length === 0 ? (
          <div className="gary-plan-empty-workers">
            <span>No workers are currently executing tasks.</span>
            {onNavigateTab ? (
              <button
                type="button"
                className="gary-btn gary-btn--xs gary-btn--secondary"
                onClick={() => onNavigateTab("board")}
              >
                Open Board for Starter Prompts
              </button>
            ) : null}
          </div>
        ) : (
          <div className="gary-plan-worker-grid">
            {activeWorkers.map((worker) => {
              const assigned = worker.current_task_id
                ? taskById.get(worker.current_task_id)
                : undefined;
              return (
                <div key={worker.session_id} className="gary-plan-worker-card">
                  <div className="gary-plan-worker-card__head">
                    <span className="gary-status-dot gary-status-dot--live" aria-hidden="true" />
                    <span className="gary-plan-worker-card__model">
                      {worker.model ?? worker.client_name}
                    </span>
                    <span className="gary-badge gary-badge--info">{worker.status}</span>
                  </div>
                  <div className="gary-plan-worker-card__meta">
                    <span>{worker.client_name}</span>
                    <span>PID {worker.pid}</span>
                  </div>
                  <div className="gary-plan-worker-card__task">
                    {assigned ? (
                      <>
                        <code>{assigned.task_id}</code>
                        <span>{assigned.title}</span>
                      </>
                    ) : worker.current_task_id ? (
                      <code>{worker.current_task_id}</code>
                    ) : (
                      <span className="gary-muted-text">Idle / awaiting claim_task()</span>
                    )}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* 3. Wave-by-Wave Roadmap & Progress Timeline */}
      <section className="gary-plan-roadmap" aria-label="Wave roadmap">
        <div className="gary-plan-toolbar">
          <div className="gary-plan-filters" role="group" aria-label="Filter plan by status">
            {filterOptions.map((opt) => {
              const isActive = statusFilter === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  aria-pressed={isActive}
                  className={`gary-filter-pill gary-btn gary-btn--xs ${
                    isActive
                      ? "gary-filter-pill--active gary-btn--primary"
                      : "gary-btn--secondary"
                  }`}
                  onClick={() => setStatusFilter(opt.id)}
                >
                  {opt.label}
                </button>
              );
            })}
          </div>

          <input
            type="search"
            className="gary-input gary-plan-search"
            placeholder="Filter tasks, specs, modules, or workers..."
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            aria-label="Filter development plan items"
          />
        </div>

        {copyError ? (
          <div className="gary-inline-alert" role="alert">
            Clipboard copy failed: {copyError}
          </div>
        ) : null}

        {normalizedWaves.length === 0 ? (
          <div className="gary-card gary-empty-state">
            <p>No plan items match the current filter.</p>
          </div>
        ) : (
          <div className="gary-plan-waves">
            {normalizedWaves.map(({ wave, tasks, done, total, percent }) => (
              <article key={wave.wave_number} className="gary-card gary-plan-wave-card">
                <header className="gary-plan-wave-card__header">
                  <div className="gary-plan-wave-card__title-group">
                    <h3 className="gary-plan-wave-card__title">
                      Wave {wave.wave_number}
                    </h3>
                    <span
                      className={`gary-mode-tag gary-mode-tag--${wave.mode === "parallel" ? "parallel" : "serial"}`}
                    >
                      {wave.mode.toUpperCase()}
                    </span>
                    {wave.blocked_by_waves.length > 0 ? (
                      <span className="gary-plan-wave-card__deps">
                        After Wave {wave.blocked_by_waves.join(", ")}
                      </span>
                    ) : null}
                  </div>
                  <div className="gary-plan-wave-card__progress">
                    <span>
                      {done}/{total} done ({percent}%)
                    </span>
                    <div className="gary-plan-wave-bar" aria-hidden="true">
                      <div
                        className="gary-plan-wave-bar__fill"
                        style={{ width: `${percent}%` }}
                      />
                    </div>
                  </div>
                </header>

                <div className="gary-plan-task-list">
                  {tasks.map((task) => {
                    const worker = resolveWorkerForTask(task, sessionById);
                    const expanded = expandedTaskId === task.task_id;
                    return (
                      <div
                        key={task.task_id}
                        className={`gary-plan-task-row ${expanded ? "gary-plan-task-row--expanded" : ""}`}
                      >
                        <div
                          className="gary-plan-task-row__main"
                          role="button"
                          tabIndex={0}
                          aria-expanded={expanded}
                          onClick={() =>
                            setExpandedTaskId((cur) =>
                              cur === task.task_id ? null : task.task_id,
                            )
                          }
                          onKeyDown={(e) => {
                            if (e.key === "Enter" || e.key === " ") {
                              e.preventDefault();
                              setExpandedTaskId((cur) =>
                                cur === task.task_id ? null : task.task_id,
                              );
                            }
                          }}
                        >
                          <div className="gary-plan-task-row__left">
                            <span className={`gary-status-pill ${taskStatusClass(task.status)}`}>
                              {task.status.replace("_", " ")}
                            </span>
                            <code className="gary-plan-task-id">{task.task_id}</code>
                            {(task.complexity || task.recommended_model) ? (
                              <span
                                className="gary-badge gary-badge--tier"
                                title="Recommended model routing tier"
                              >
                                {[task.complexity, task.recommended_model].filter(Boolean).join(" · ")}
                              </span>
                            ) : null}
                            <span className="gary-plan-task-title">{task.title}</span>
                          </div>

                          <div className="gary-plan-task-row__right">
                            <span
                              className={`gary-plan-worker-pill ${
                                worker?.isLive
                                  ? "gary-plan-worker-pill--live"
                                  : worker
                                    ? "gary-plan-worker-pill--past"
                                    : "gary-plan-worker-pill--none"
                              }`}
                            >
                              {worker ? (
                                <>
                                  {worker.isLive ? (
                                    <span
                                      className="gary-status-dot gary-status-dot--live"
                                      aria-hidden="true"
                                    />
                                  ) : null}
                                  <span>
                                    {worker.isLive
                                      ? `${worker.label} (${worker.status})`
                                      : `by ${worker.label} (${worker.status})`}
                                  </span>
                                </>
                              ) : (
                                <span>Unassigned</span>
                              )}
                            </span>
                            <span className="gary-plan-task-chevron" aria-hidden="true">
                              {expanded ? "▾" : "▸"}
                            </span>
                          </div>
                        </div>

                        {expanded ? (
                          <div className="gary-plan-task-details">
                            <div className="gary-plan-task-details__meta">
                              <span>Priority: P{task.priority}</span>
                              {task.depends_on.length > 0 ? (
                                <span>Depends on: {task.depends_on.join(", ")}</span>
                              ) : null}
                              {task.branch_name ? (
                                <span>
                                  Branch: <code>{task.branch_name}</code>
                                </span>
                              ) : null}
                              {task.modules.length > 0 ? (
                                <span>Modules: {task.modules.join(", ")}</span>
                              ) : null}
                            </div>

                            {task.spec ? (
                              <div className="gary-plan-detail-block">
                                <strong>What we are building</strong>
                                <p>{task.spec}</p>
                              </div>
                            ) : null}

                            {task.acceptance_criteria ? (
                              <div className="gary-plan-detail-block">
                                <strong>Acceptance criteria</strong>
                                <p>{task.acceptance_criteria}</p>
                              </div>
                            ) : null}

                            <div className="gary-plan-task-actions">
                              {task.status !== "done" ? (
                                <button
                                  type="button"
                                  className="gary-btn gary-btn--xs gary-btn--secondary"
                                  onClick={() => void handleCopyStarterPrompt(task)}
                                >
                                  {copiedTaskId === task.task_id
                                    ? "Copied Prompt ✓"
                                    : "Copy Starter Prompt"}
                                </button>
                              ) : null}
                              {task.status === "review" && (onInspectTask || onNavigateTab) ? (
                                <button
                                  type="button"
                                  className="gary-btn gary-btn--xs gary-btn--primary"
                                  onClick={() =>
                                    onInspectTask
                                      ? onInspectTask(task.task_id, "gate")
                                      : onNavigateTab?.("gate")
                                  }
                                >
                                  Review in Gate
                                </button>
                              ) : null}
                              {onInspectTask || onNavigateTab ? (
                                <button
                                  type="button"
                                  className="gary-btn gary-btn--xs gary-btn--ghost"
                                  onClick={() =>
                                    onInspectTask
                                      ? onInspectTask(task.task_id, "board")
                                      : onNavigateTab?.("board")
                                  }
                                >
                                  Open in Board
                                </button>
                              ) : null}
                            </div>
                          </div>
                        ) : null}
                      </div>
                    );
                  })}
                </div>
              </article>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
