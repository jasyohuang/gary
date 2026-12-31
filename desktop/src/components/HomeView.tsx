import { useMemo, useState } from "react";
import { copyTextToClipboard } from "../lib/clipboard";
import {
  computeNextActions,
  quietSummary,
  type ActionIntent,
  type NextAction,
} from "../lib/nextActions";
import { buildPrompt, PROMPT_LABELS, type PromptKind } from "../lib/prompts";
import {
  activePlanTasks,
  agentName,
  buildTaskMap,
  countStages,
  percentDone,
  plural,
  STAGE_LABELS,
  type TaskStage,
} from "../lib/tasks";
import { formatRelativeTime } from "../lib/time";
import type { DesktopSnapshot, SessionDto, StarterPromptDto } from "../types/gary";
import { CheckIcon, CopyIcon } from "./Icons";
import type { DesktopTab } from "./Sidebar";

export interface HomeViewProps {
  snapshot: DesktopSnapshot;
  onNavigateTab: (tab: DesktopTab) => void;
  onInspectTask: (taskId: string, preferredTab?: "tasks" | "review") => void;
  onInspectFile: (filePath: string) => void;
  onFetchStarterPrompt: (taskId: string) => Promise<StarterPromptDto>;
  /** Brings back the takeover dialog. */
  onReviewTakeover: () => void;
  onNotify: (message: string) => void;
}

const MAX_ACTIONS = 5;
const MAX_FILES_PER_AGENT = 6;
const STAGE_ORDER: TaskStage[] = [
  "done",
  "review",
  "in_progress",
  "ready",
  "blocked",
  "orphaned",
];

/** Files changed in the task's worktree, without the folders that contain them. */
function changedFiles(taskId: string, snapshot: DesktopSnapshot): string[] {
  return snapshot.radar_nodes
    .filter((n) => !n.is_dir && n.touching_tasks.includes(taskId))
    .map((n) => n.file_path);
}

function agentActivity(session: SessionDto): string {
  if (session.current_task_id) {
    if (session.status === "testing") return "Testing";
    if (session.status === "idle") return "Paused";
    return "Working";
  }
  if (session.role === "mastermind") return "Planning";
  // Submitted work still needs a review, so this is not called "done".
  if (session.completed_tasks_count > 0) {
    return `Submitted ${plural(session.completed_tasks_count, "task")}`;
  }
  return "Waiting for a task";
}

export function HomeView({
  snapshot,
  onNavigateTab,
  onInspectTask,
  onInspectFile,
  onFetchStarterPrompt,
  onReviewTakeover,
  onNotify,
}: HomeViewProps) {
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [showAllActions, setShowAllActions] = useState(false);

  const taskMap = useMemo(() => buildTaskMap(snapshot.tasks), [snapshot.tasks]);
  const actions = useMemo(() => computeNextActions(snapshot), [snapshot]);
  const visibleActions = showAllActions ? actions : actions.slice(0, MAX_ACTIONS);

  async function copy(key: string, text: string, label: string) {
    if (await copyTextToClipboard(text)) {
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey((cur) => (cur === key ? null : cur)), 2000);
      onNotify(`Copied the ${label}. Paste it into your AI coding tool.`);
    } else {
      onNotify("Could not access the clipboard");
    }
  }

  const copyPrompt = (key: string, kind: PromptKind) =>
    copy(key, buildPrompt(kind, snapshot), PROMPT_LABELS[kind]);

  async function run(key: string, intent: ActionIntent) {
    switch (intent.type) {
      case "review":
        onInspectTask(intent.taskId, "review");
        break;
      case "open-task":
        onInspectTask(intent.taskId, "tasks");
        break;
      case "open-file":
        onInspectFile(intent.filePath);
        break;
      case "open-security":
        onNavigateTab("security");
        break;
      case "takeover":
        onReviewTakeover();
        break;
      case "copy-prompt":
        await copyPrompt(key, intent.prompt);
        break;
      case "copy-starter":
        try {
          const prompt = await onFetchStarterPrompt(intent.taskId);
          await copy(key, prompt.prompt_text, `starter prompt for ${intent.taskId}`);
        } catch {
          // useGary shows the reason in the error banner.
        }
        break;
    }
  }

  const renderAction = (action: NextAction) => {
    const copies = action.primary.intent.type.startsWith("copy");
    const copied = copiedKey === action.id;
    return (
      <li key={action.id} className={`gary-action gary-action--${action.tone}`}>
        <div className="gary-action__text">
          <strong>{action.title}</strong>
          <span>{action.detail}</span>
        </div>
        <div className="gary-action__buttons">
          {action.secondary ? (
            <button
              type="button"
              className="gary-btn gary-btn--ghost"
              onClick={() => void run(`${action.id}:2`, action.secondary!.intent)}
            >
              {action.secondary.label}
            </button>
          ) : null}
          <button
            type="button"
            className={`gary-btn ${
              action.tone === "info" ? "gary-btn--secondary" : "gary-btn--primary"
            }`}
            onClick={() => void run(action.id, action.primary.intent)}
          >
            {copies ? copied ? <CheckIcon size={14} /> : <CopyIcon size={14} /> : null}
            <span>{copied ? "Copied" : action.primary.label}</span>
          </button>
        </div>
      </li>
    );
  };

  const promptButton = (key: string, kind: PromptKind, label: string, primary = false) => (
    <button
      type="button"
      className={`gary-btn ${primary ? "gary-btn--primary" : "gary-btn--secondary"}`}
      onClick={() => void copyPrompt(key, kind)}
    >
      {copiedKey === key ? <CheckIcon size={14} /> : <CopyIcon size={14} />}
      <span>{copiedKey === key ? "Copied" : label}</span>
    </button>
  );

  if (snapshot.tasks.length === 0) {
    const mastermind = snapshot.sessions.find((s) => s.is_alive && s.role === "mastermind");
    return (
      <div className="gary-home">
        <section className="gary-panel gary-getting-started" aria-labelledby="home-start">
          <h2 id="home-start" className="gary-home__heading">
            Let's plan {snapshot.project_name}
          </h2>
          <p className="gary-home__lead">
            Gary doesn't write code itself. It gives your AI coding tools a shared plan, so you
            start by pasting a prompt into one of them.
          </p>
          <ol className="gary-start-steps">
            <li>
              <div>
                <strong>Connect your AI tools, once</strong>
                <span>
                  Run <code className="gary-code-inline">gary setup</code> in a terminal, then
                  restart Claude Code, Codex, OpenCode or Antigravity.
                </span>
              </div>
              <button
                type="button"
                className="gary-btn gary-btn--secondary"
                onClick={() => void copy("setup", "gary setup", "setup command")}
              >
                {copiedKey === "setup" ? <CheckIcon size={14} /> : <CopyIcon size={14} />}
                <span>{copiedKey === "setup" ? "Copied" : "Copy command"}</span>
              </button>
            </li>
            <li className={snapshot.blueprint_path ? "gary-start-steps__done" : undefined}>
              <div>
                <strong>Talk through your idea (optional)</strong>
                <span>
                  {snapshot.blueprint_path
                    ? `Done. Your blueprint is in ${snapshot.blueprint_path}.`
                    : "Your AI tool interviews you and writes a blueprint. Skip this if you already know what you want."}
                </span>
              </div>
              {promptButton("start-brainstorm", "brainstorm", "Copy brainstorm prompt")}
            </li>
            <li className={mastermind ? "gary-start-steps__done" : undefined}>
              <div>
                <strong>Ask for a plan</strong>
                <span>
                  {mastermind
                    ? `${agentName(mastermind)} is connected and planning. Tasks will appear here.`
                    : "The session you paste this into becomes the mastermind. It splits the work into tasks."}
                </span>
              </div>
              {promptButton("start-mastermind", "mastermind", "Copy planning prompt", true)}
            </li>
          </ol>
        </section>
      </div>
    );
  }

  const planTasks = activePlanTasks(snapshot);
  const counts = countStages(planTasks, taskMap);
  const percent = percentDone(counts.done, planTasks.length);
  const plan = snapshot.plans.find((p) => p.plan_id === snapshot.active_plan_id);
  const doc = snapshot.mastermind_doc;

  const agents = snapshot.sessions
    .filter((s) => s.is_alive)
    .sort(
      (a, b) =>
        Number(Boolean(b.current_task_id)) - Number(Boolean(a.current_task_id)) ||
        Number(b.role === "mastermind") - Number(a.role === "mastermind") ||
        b.last_seen - a.last_seen,
    );
  const recentLog = [...snapshot.mastermind_log]
    .sort((a, b) => b.created_at - a.created_at)
    .slice(0, 5);

  return (
    <div className="gary-home">
      <section aria-labelledby="home-next">
        <h2 id="home-next" className="gary-home__heading">
          {actions.length > 0 ? "What needs you now" : "Nothing needs you right now"}
        </h2>
        {actions.length > 0 ? (
          <ul className="gary-action-list">{visibleActions.map(renderAction)}</ul>
        ) : (
          <p className="gary-home__lead">{quietSummary(snapshot)}</p>
        )}
        {actions.length > MAX_ACTIONS ? (
          <button
            type="button"
            className="gary-btn gary-btn--ghost gary-btn--sm"
            onClick={() => setShowAllActions((prev) => !prev)}
          >
            {showAllActions ? "Show fewer" : `Show ${actions.length - MAX_ACTIONS} more`}
          </button>
        ) : null}
      </section>

      <section className="gary-panel" aria-labelledby="home-progress">
        <div className="gary-panel-header">
          <div>
            <h2 id="home-progress" className="gary-panel-title">
              {plan ? plan.title : "Progress"}
            </h2>
            <p className="gary-panel-subtitle">
              {plan?.goal || doc.project_goal || "All planned tasks"}
            </p>
          </div>
          <button
            type="button"
            className="gary-btn gary-btn--ghost gary-btn--sm"
            onClick={() => onNavigateTab("tasks")}
          >
            See all tasks
          </button>
        </div>
        <div className="gary-home-progress">
          <strong>{percent}%</strong>
          <div
            className="gary-stage-bar"
            role="progressbar"
            aria-label="Plan progress"
            aria-valuenow={percent}
            aria-valuemin={0}
            aria-valuemax={100}
          >
            {STAGE_ORDER.filter((s) => counts[s] > 0).map((stage) => (
              <span
                key={stage}
                className={`gary-stage-bar__part gary-stage--${stage}`}
                style={{ flexGrow: counts[stage] }}
                title={`${STAGE_LABELS[stage]}: ${counts[stage]}`}
              />
            ))}
          </div>
        </div>
        <ul className="gary-stage-legend">
          {STAGE_ORDER.filter((s) => counts[s] > 0).map((stage) => (
            <li key={stage}>
              <span className={`gary-stage-dot gary-stage--${stage}`} aria-hidden="true" />
              {counts[stage]} {STAGE_LABELS[stage].toLowerCase()}
            </li>
          ))}
        </ul>
      </section>

      <div className="gary-home-grid">
        <section className="gary-panel" aria-labelledby="home-agents">
          <div className="gary-panel-header">
            <h2 id="home-agents" className="gary-panel-title">
              Agents
            </h2>
            <span className="gary-muted">{agents.length} connected</span>
          </div>
          {agents.length === 0 ? (
            <p className="gary-muted">
              No agents are connected. Copy a prompt above and paste it into your AI tool.
            </p>
          ) : (
            <ul className="gary-agent-list">
              {agents.map((session) => {
                const task = session.current_task_id
                  ? taskMap.get(session.current_task_id)
                  : undefined;
                const files = task ? changedFiles(task.task_id, snapshot) : [];
                return (
                  <li key={session.session_id} className="gary-agent">
                    <div className="gary-agent__head">
                      <span
                        className={`gary-status-dot gary-status-dot--${
                          session.current_task_id ? "live" : "idle"
                        }`}
                        aria-hidden="true"
                      />
                      <strong>{agentName(session)}</strong>
                      {session.role === "mastermind" ? (
                        <span className="gary-badge gary-badge--wave">Mastermind</span>
                      ) : null}
                      <span className="gary-agent__status">
                        {agentActivity(session)}
                        {" · "}
                        {formatRelativeTime(session.last_seen, snapshot.generated_at)}
                      </span>
                    </div>
                    {task ? (
                      <button
                        type="button"
                        className="gary-link-btn gary-agent__task"
                        onClick={() => onInspectTask(task.task_id)}
                      >
                        {task.task_id}: {task.title}
                      </button>
                    ) : null}
                    {task ? (
                      files.length > 0 ? (
                        <div className="gary-chip-list">
                          {files.slice(0, MAX_FILES_PER_AGENT).map((file) => (
                            <button
                              key={file}
                              type="button"
                              className="gary-touch-chip"
                              title={`Show ${file}`}
                              onClick={() => onInspectFile(file)}
                            >
                              {file}
                            </button>
                          ))}
                          {files.length > MAX_FILES_PER_AGENT ? (
                            <span className="gary-muted">
                              +{files.length - MAX_FILES_PER_AGENT} more
                            </span>
                          ) : null}
                        </div>
                      ) : (
                        <span className="gary-muted">No files changed yet</span>
                      )
                    ) : null}
                  </li>
                );
              })}
            </ul>
          )}
        </section>

        <div className="gary-home-aside">
          <section className="gary-panel" aria-labelledby="home-notes">
            <h2 id="home-notes" className="gary-panel-title">
              Mastermind's notes
            </h2>
            {doc.current_phase ? <p>{doc.current_phase}</p> : null}
            {doc.next_steps.length > 0 ? (
              <>
                <h3 className="gary-home__subheading">Next steps</h3>
                <ul className="gary-home-notes">
                  {doc.next_steps.map((step, i) => (
                    <li key={i}>{step}</li>
                  ))}
                </ul>
              </>
            ) : null}
            {recentLog.length > 0 ? (
              <>
                <h3 className="gary-home__subheading">Recent activity</h3>
                <ul className="gary-home-notes">
                  {recentLog.map((entry) => (
                    <li key={entry.entry_id}>
                      {entry.summary}{" "}
                      <span className="gary-muted">
                        {formatRelativeTime(entry.created_at, snapshot.generated_at)}
                      </span>
                    </li>
                  ))}
                </ul>
              </>
            ) : null}
            {!doc.current_phase && doc.next_steps.length === 0 && recentLog.length === 0 ? (
              <p className="gary-muted">The mastermind hasn't written any notes yet.</p>
            ) : null}
          </section>

          <section className="gary-panel" aria-labelledby="home-prompts">
            <h2 id="home-prompts" className="gary-panel-title">
              Prompts for your AI tools
            </h2>
            <p className="gary-panel-subtitle">Copy one and paste it into a new session.</p>
            <div className="gary-home-prompts">
              {promptButton("side-brainstorm", "brainstorm", "Brainstorm an idea")}
              {promptButton("side-mastermind", "mastermind", "Plan new work")}
              {promptButton("side-takeover", "takeover", "Hand over the mastermind role")}
            </div>
          </section>
        </div>
      </div>
    </div>
  );
}
