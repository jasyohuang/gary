import type { DesktopSnapshot } from "../types/gary";

/** The prompts people paste into their AI coding tool to move a project along. */
export type PromptKind = "brainstorm" | "mastermind" | "takeover";

export const PROMPT_LABELS: Record<PromptKind, string> = {
  brainstorm: "brainstorm prompt",
  mastermind: "planning prompt",
  takeover: "mastermind takeover prompt",
};

export function buildPrompt(kind: PromptKind, snapshot: DesktopSnapshot): string {
  const repo = snapshot.repo_root;
  const blueprint = snapshot.blueprint_path;
  switch (kind) {
    case "brainstorm":
      return [
        `Follow the \`gary-brainstorm\` skill for repository \`${repo}\` (${snapshot.project_name}).`,
        "",
        "Interview me on goals, architecture, constraints, and verification criteria, then write a structured `docs/BLUEPRINT.md` ready for Mastermind task decomposition.",
      ].join("\n");
    case "mastermind":
      return `Follow the \`gary-mastermind\` skill for repository \`${repo}\`${
        blueprint ? ` using blueprint \`${blueprint}\`` : ""
      }. Register a mastermind session, plan tasks and module locks with \`gary/plan_tasks\`, and return worker starter prompts.`;
    case "takeover":
      return [
        `Follow the \`gary-mastermind\` skill strictly for repository \`${repo}\`.`,
        "",
        `1. Call \`register_session(role="mastermind", model="<your-model>", force_takeover=true, reason="User-requested Mastermind takeover", repo_path="${repo}")\` and save \`session_id\`.`,
        `2. Wait for human approval if a takeover prompt appears in the G.A.R.Y. dashboard.${
          blueprint ? ` Read \`${blueprint}\` if needed, then` : " Then"
        } call \`sync_state(session_id="<session_id>")\` to review \`mastermind_doc\`, \`mastermind_log\`, active tasks, and locks before continuing coordination.`,
      ].join("\n");
  }
}
