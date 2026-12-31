import type { DesktopSnapshot, SecurityFindingDto } from "../types/gary";
import { plural } from "./tasks";

export const isIgnored = (f: SecurityFindingDto) => f.ignored_reason !== null;

/** Serious and not ignored. */
export const isSerious = (f: SecurityFindingDto) => f.severity === "must_fix" && !isIgnored(f);

/** Whether open serious problems stop a merge, or only show a warning. */
export const isStrict = (snapshot: DesktopSnapshot) =>
  snapshot.workflow_config.security_policy !== "warn";

export const place = (f: SecurityFindingDto) =>
  f.line === null ? f.file_path : `${f.file_path}:${f.line}`;

export interface SecurityEntry {
  /** Unique in the list: two tasks can have the same finding. */
  key: string;
  finding: SecurityFindingDto;
  /** Set if the problem is only in a task that is not merged yet. */
  openTask: string | null;
}

const rank = (f: SecurityFindingDto) => (isIgnored(f) ? 2 : f.severity === "must_fix" ? 0 : 1);

/** Every known problem, in unmerged tasks and in the project, most serious first. */
export function allFindings(snapshot: DesktopSnapshot): SecurityEntry[] {
  const { findings, task_findings: byTask } = snapshot.security;
  const inTasks = Object.entries(byTask).flatMap(([taskId, list]) =>
    list.map((finding) => ({ key: `${taskId}:${finding.finding_id}`, finding, openTask: taskId })),
  );
  const inProject = findings.map((finding) => ({
    key: finding.finding_id,
    finding,
    openTask: null,
  }));
  return [...inTasks, ...inProject].sort((a, b) => rank(a.finding) - rank(b.finding));
}

/** Enough for one task. A longer list does not fit in one prompt. */
const MAX_IN_PROMPT = 20;

const describe = (f: SecurityFindingDto) =>
  `- ${f.title}, in \`${place(f)}\`. ${f.fix || f.why}`.trim();

const HONEST_FIX =
  "Fix the cause. Do not hide or reword code only to get past the check. If a password or key was in the code, tell me which one, because I also have to replace it with a new one.";

/** A prompt that makes an AI tool fix problems the Gary way, as a task. */
export function fixPrompt(snapshot: DesktopSnapshot, entries: SecurityEntry[]): string {
  const task = entries[0]?.openTask;
  const list = entries.slice(0, MAX_IN_PROMPT).map((e) => describe(e.finding));
  const intro = task
    ? `Follow the \`gary-worker\` skill for repository \`${snapshot.repo_root}\` and continue task ${task}. Gary's security check found ${plural(entries.length, "problem")} in it:`
    : `Follow the \`gary-mastermind\` skill for repository \`${snapshot.repo_root}\`. Plan the smallest set of tasks that fixes ${
        entries.length === 1 ? "this security problem" : "these security problems"
      }:`;
  return [intro, "", ...list, "", HONEST_FIX].join("\n");
}

/** What a worker reads when a task goes back because of these problems. */
export const sendBackNote = (findings: SecurityFindingDto[]) =>
  ["Fix these security problems:", ...findings.map(describe)].join("\n");
