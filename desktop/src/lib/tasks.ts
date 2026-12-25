import type { DesktopSnapshot, SessionDto, TaskDto } from "../types/gary";

/**
 * What a task needs next. The stored status says "ready" even while a task
 * still waits on others, so every view derives its counts from this instead.
 */
export type TaskStage =
  | "ready"
  | "in_progress"
  | "review"
  | "blocked"
  | "orphaned"
  | "done";

export const STAGE_LABELS: Record<TaskStage, string> = {
  ready: "Ready to start",
  in_progress: "In progress",
  review: "Needs review",
  blocked: "Waiting",
  orphaned: "Stuck",
  done: "Done",
};

export type TaskMap = Map<string, TaskDto>;

export function buildTaskMap(tasks: TaskDto[]): TaskMap {
  return new Map(tasks.map((t) => [t.task_id, t]));
}

export function unmetDependencies(task: TaskDto, taskMap: TaskMap): string[] {
  return task.depends_on.filter((id) => taskMap.get(id)?.status !== "done");
}

/** Unmerged tasks that are changing the same files as this unstarted one. */
export function fileOverlaps(task: TaskDto): string[] {
  return task.overlaps_with ?? [];
}

export function taskStage(task: TaskDto, taskMap: TaskMap): TaskStage {
  switch (task.status) {
    case "done":
    case "review":
    case "in_progress":
    case "orphaned":
      return task.status;
    // The backend's own "blocked" means rejected three times: nobody can claim
    // it until a person starts it over.
    case "blocked":
      return "orphaned";
    default:
      return unmetDependencies(task, taskMap).length > 0 || fileOverlaps(task).length > 0
        ? "blocked"
        : "ready";
  }
}

/** Why a waiting or stuck task isn't moving, in one short sentence. */
export function waitingReason(task: TaskDto, taskMap: TaskMap): string | null {
  if (task.status === "orphaned") return "Its agent disconnected before finishing";
  if (task.status === "blocked") return "Sent back three times. Start it over with a new approach";
  if (taskStage(task, taskMap) !== "blocked") return null;
  const deps = unmetDependencies(task, taskMap);
  if (deps.length > 0) return `Waiting for ${deps.join(", ")}`;
  const overlaps = fileOverlaps(task);
  if (overlaps.length > 0) return `Changes the same files as ${overlaps.join(", ")}`;
  return null;
}

export type StageCounts = Record<TaskStage, number>;

export function countStages(tasks: TaskDto[], taskMap: TaskMap): StageCounts {
  const counts: StageCounts = {
    ready: 0,
    in_progress: 0,
    review: 0,
    blocked: 0,
    orphaned: 0,
    done: 0,
  };
  for (const task of tasks) counts[taskStage(task, taskMap)] += 1;
  return counts;
}

/** Rounded down like the backend, so 100% always means everything is merged. */
export function percentDone(done: number, total: number): number {
  return total > 0 ? Math.floor((done / total) * 100) : 0;
}

/** Tasks of the active plan, or every task when there is no plan. */
export function activePlanTasks(snapshot: DesktopSnapshot): TaskDto[] {
  const planId = snapshot.active_plan_id;
  if (!planId) return snapshot.tasks;
  const scoped = snapshot.tasks.filter((t) => t.plan_id === planId);
  return scoped.length > 0 ? scoped : snapshot.tasks;
}

export function agentName(session: SessionDto): string {
  const client =
    session.client_name && session.client_name !== "unknown" ? session.client_name : null;
  if (client && session.model) return `${client} (${session.model})`;
  return client ?? session.model ?? "An agent";
}

export function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** True when both tasks own some of the same files. A folder covers its contents. */
export function modulesOverlap(a: TaskDto, b: TaskDto): boolean {
  const covers = (outer: string, inner: string) =>
    inner === outer || inner.startsWith(`${outer.replace(/\/+$/, "")}/`);
  return a.modules.some((x) => b.modules.some((y) => covers(x, y) || covers(y, x)));
}
