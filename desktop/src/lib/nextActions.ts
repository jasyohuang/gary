import type { DesktopSnapshot, TaskDto } from "../types/gary";
import type { PromptKind } from "./prompts";
import { isSerious, isStrict } from "./security";
import { agentName, buildTaskMap, countStages, plural, taskStage } from "./tasks";

export type ActionTone = "warn" | "danger" | "accent" | "info";

/** What the button on a card does. HomeView turns these into handlers. */
export type ActionIntent =
  | { type: "review"; taskId: string }
  | { type: "open-task"; taskId: string }
  | { type: "open-file"; filePath: string }
  | { type: "copy-starter"; taskId: string }
  | { type: "copy-prompt"; prompt: PromptKind }
  | { type: "open-security" }
  | { type: "takeover" };

export interface NextAction {
  id: string;
  tone: ActionTone;
  title: string;
  detail: string;
  primary: { label: string; intent: ActionIntent };
  secondary?: { label: string; intent: ActionIntent };
}

const byPriority = (a: TaskDto, b: TaskDto) =>
  b.priority - a.priority || a.task_id.localeCompare(b.task_id);

/**
 * Everything that is waiting on the person, most urgent first. Empty means the
 * agents can carry on by themselves.
 */
export function computeNextActions(snapshot: DesktopSnapshot): NextAction[] {
  const actions: NextAction[] = [];
  if (snapshot.tasks.length === 0) return actions;

  const taskMap = buildTaskMap(snapshot.tasks);
  const inStage = (stage: string) =>
    snapshot.tasks.filter((t) => taskStage(t, taskMap) === stage).sort(byPriority);
  const counts = countStages(snapshot.tasks, taskMap);
  const { max_parallel_workers: maxWorkers, merge_policy: mergePolicy } =
    snapshot.workflow_config;

  const takeover = snapshot.pending_takeover;
  if (takeover) {
    actions.push({
      id: "takeover",
      tone: "warn",
      title: `${takeover.challenger_client} wants to become the mastermind`,
      detail: takeover.reason || "Only one mastermind can plan at a time. Approve or deny it.",
      primary: { label: "Decide", intent: { type: "takeover" } },
    });
  }

  const seenPairs = new Set<string>();
  for (const c of snapshot.collisions) {
    const pair = [c.task_a, c.task_b].sort().join("+");
    if (c.severity !== "red" || seenPairs.has(pair)) continue;
    seenPairs.add(pair);
    actions.push({
      id: `collision-${pair}`,
      tone: "danger",
      title: `${c.task_a} and ${c.task_b} are changing related code`,
      detail: `Both affect ${c.file}. Merge one before the other goes further.`,
      primary: { label: "Show file", intent: { type: "open-file", filePath: c.file } },
    });
  }

  for (const t of inStage("orphaned")) {
    if (t.status === "blocked") {
      actions.push({
        id: `stuck-${t.task_id}`,
        tone: "danger",
        title: `${t.task_id} was sent back three times`,
        detail: `“${t.title}” needs a different approach. Start it over with a note.`,
        primary: { label: "Open task", intent: { type: "open-task", taskId: t.task_id } },
      });
      continue;
    }
    actions.push({
      id: `stuck-${t.task_id}`,
      tone: "danger",
      title: `${t.task_id} lost its agent`,
      detail: `“${t.title}” stopped before it was finished. Its work so far is kept.`,
      primary: {
        label: "Copy prompt to resume",
        intent: { type: "copy-starter", taskId: t.task_id },
      },
      secondary: { label: "Details", intent: { type: "open-task", taskId: t.task_id } },
    });
  }

  const mastermindMerges = mergePolicy === "mastermind_approve";
  for (const t of inStage("review")) {
    const serious = (snapshot.security.task_findings[t.task_id] ?? []).filter(isSerious).length;
    if (serious > 0) {
      actions.push({
        id: `review-${t.task_id}`,
        tone: "danger",
        title: `${t.task_id} has ${plural(serious, "serious security problem")}`,
        detail: isStrict(snapshot)
          ? `“${t.title}” can't be merged until ${serious === 1 ? "it is" : "they are"} fixed, or you decide otherwise.`
          : `“${t.title}” is waiting for you. Look at this before you merge.`,
        primary: { label: "Review changes", intent: { type: "review", taskId: t.task_id } },
      });
      continue;
    }
    actions.push({
      id: `review-${t.task_id}`,
      tone: "accent",
      title: `Review ${t.task_id}: ${t.title}`,
      detail: mastermindMerges
        ? "Finished. The mastermind may merge it, or you can review it yourself."
        : "Finished and waiting for you. Nothing is merged until you approve it.",
      primary: { label: "Review changes", intent: { type: "review", taskId: t.task_id } },
    });
  }

  const inProject = snapshot.security.findings.filter(isSerious).length;
  if (inProject > 0) {
    actions.push({
      id: "security",
      tone: "danger",
      title: `The project has ${plural(inProject, "serious security problem")}`,
      detail: "Copy a fix prompt for your AI tool, or ignore it with a reason.",
      primary: { label: "Open Security", intent: { type: "open-security" } },
    });
  } else if (snapshot.security.scanned_at === null) {
    actions.push({
      id: "security",
      tone: "info",
      title: "Check this project for security problems",
      detail: "Takes a few seconds, and nothing leaves your computer.",
      primary: { label: "Open Security", intent: { type: "open-security" } },
    });
  }

  const freeSlots = Math.max(0, maxWorkers - counts.in_progress);
  for (const t of inStage("ready").slice(0, freeSlots)) {
    actions.push({
      id: `start-${t.task_id}`,
      tone: "info",
      title: `Start ${t.task_id}: ${t.title}`,
      detail: "Ready for an agent. Paste the prompt into a new session of your AI tool.",
      primary: {
        label: "Copy starter prompt",
        intent: { type: "copy-starter", taskId: t.task_id },
      },
      secondary: { label: "Details", intent: { type: "open-task", taskId: t.task_id } },
    });
  }

  const unfinished = snapshot.tasks.length - counts.done;
  const hasMastermind = snapshot.sessions.some((s) => s.is_alive && s.role === "mastermind");
  if (unfinished === 0) {
    actions.push({
      id: "plan-next",
      tone: "accent",
      title: "Everything planned is merged",
      detail: "Describe the next piece of work and the mastermind will split it into tasks.",
      primary: {
        label: "Copy planning prompt",
        intent: { type: "copy-prompt", prompt: "mastermind" },
      },
    });
  } else if (!hasMastermind && !takeover) {
    actions.push({
      id: "no-mastermind",
      tone: "info",
      title: "No mastermind is connected",
      detail: "Agents can finish their tasks, but nobody is planning or checking on them.",
      primary: {
        label: "Copy prompt to reconnect",
        intent: { type: "copy-prompt", prompt: "takeover" },
      },
    });
  }

  return actions;
}

/** One line for when nothing needs the person. */
export function quietSummary(snapshot: DesktopSnapshot): string {
  const counts = countStages(snapshot.tasks, buildTaskMap(snapshot.tasks));
  const working = snapshot.sessions.filter((s) => s.is_alive && s.current_task_id);
  if (working.length === 1) {
    return `${agentName(working[0])} is working on ${working[0].current_task_id}.`;
  }
  if (counts.in_progress > 0) {
    return `${plural(counts.in_progress, "task")} in progress, ${counts.blocked} waiting.`;
  }
  return `${plural(counts.done, "task")} done so far.`;
}
