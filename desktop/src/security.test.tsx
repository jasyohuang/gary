import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { computeNextActions } from "./lib/nextActions";
import { allFindings, fixPrompt } from "./lib/security";
import { makeSnapshot, renderApp, type Handler } from "./test/backend";
import type { DesktopSnapshot, SecurityDto, SecurityFindingDto } from "./types/gary";

const finding = (id: string, extra: Partial<SecurityFindingDto> = {}): SecurityFindingDto => ({
  ...makeSnapshot().security.findings[0],
  finding_id: id,
  severity: "must_fix",
  title: `Problem ${id}`,
  file_path: `src/${id}.ts`,
  from_before: false,
  ...extra,
});

/** T003 is being worked on and T004 waits for review. */
const project = (security: Partial<SecurityDto>, policy = "block"): DesktopSnapshot => {
  const base = makeSnapshot();
  return {
    ...base,
    security: { ...base.security, findings: [], ...security },
    workflow_config: { ...base.workflow_config, security_policy: policy },
  };
};

async function open(key: string, snapshot: DesktopSnapshot, handlers: Record<string, Handler> = {}) {
  const app = renderApp({
    get_snapshot: () => snapshot,
    get_task_diff: () => Promise.reject("no diff in this test"),
    ...handlers,
  });
  await screen.findByText(/Connected · Live/);
  await app.user.keyboard(key);
  return app;
}

const card = (title: RegExp) =>
  within(screen.getAllByRole("listitem").find((li) => title.test(li.textContent ?? ""))!);

describe("the Security view", () => {
  it("lists the most serious first, and counts them in the sidebar", async () => {
    await open(
      "5",
      project({
        findings: [
          finding("small", { severity: "should_fix" }),
          finding("project"),
          finding("done", { ignored_reason: "test data" }),
        ],
        task_findings: { T004: [finding("task")] },
      }),
    );
    expect(screen.getByRole("heading", { name: "2 serious problems to fix" })).toBeTruthy();
    expect(screen.getByLabelText("2 serious security problems")).toBeTruthy();
    const titles = screen.getAllByText(/^Problem /).map((el) => el.textContent);
    expect(titles).toEqual([
      "Must fix Problem task",
      "Must fix Problem project",
      "Should fix Problem small",
    ]);
    expect(card(/Problem task/).getByRole("button", { name: "Open review" })).toBeTruthy();
  });

  it("does not call an unchecked project safe, and checks it on request", async () => {
    const { user, callsTo } = await open("5", project({ scanned_at: null }), {
      check_security: () => project({ files: 12 }),
    });
    expect(screen.getByRole("heading", { name: "Not checked yet" })).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Check this project" }));
    await screen.findByRole("heading", { name: "No open problems in what Gary can check" });
    expect(screen.getByText(/does not prove that the app is safe/)).toBeTruthy();
    expect(callsTo("check_security")).toHaveLength(1);
  });

  it("ignores a problem only with a reason, and keeps it findable", async () => {
    const { user, callsTo } = await open("5", project({ findings: [finding("key")] }), {
      ignore_finding: () => null,
      unignore_finding: () => null,
    });
    await user.click(screen.getByRole("button", { name: "Ignore…" }));
    const dialog = within(screen.getByRole("dialog", { name: "Ignore this problem" }));
    await user.click(dialog.getByRole("button", { name: "Ignore it" }));
    expect(dialog.getByRole("alert").textContent).toBe("Say why this can be ignored.");
    expect(callsTo("ignore_finding")).toEqual([]);

    await user.type(dialog.getByRole("textbox"), " only a sample ");
    await user.click(dialog.getByRole("button", { name: "Ignore it" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(callsTo("ignore_finding")).toEqual([{ finding_id: "key", reason: "only a sample" }]);

    await user.click(screen.getByRole("button", { name: "Show 1 ignored" }));
    expect(screen.getByText("Ignored because: only a sample")).toBeTruthy();
    await user.click(screen.getByRole("button", { name: "Stop ignoring" }));
    await screen.findByRole("heading", { name: "1 serious problem to fix" });
  });

  it("downloads the list of known flaws only when asked", async () => {
    const snapshot = project({ can_update_list: true });
    const { user, callsTo } = await open("5", snapshot, { update_flaw_list: () => snapshot });
    expect(callsTo("update_flaw_list")).toEqual([]);
    await user.click(screen.getByRole("button", { name: /Update list/ }));
    await screen.findByText("List of known flaws updated");
    expect(callsTo("update_flaw_list")).toHaveLength(1);
  });
});

describe("fix prompts", () => {
  it("send a task's problem to a worker and a project's problem to the mastermind", () => {
    const snapshot = project({
      findings: [finding("a", { line: null })],
      task_findings: { T003: [finding("b", { line: 7 })] },
    });
    const [b, a] = allFindings(snapshot);
    expect(fixPrompt(snapshot, [b])).toMatch(/gary-worker.*task T003[\s\S]*`src\/b\.ts:7`/);
    expect(fixPrompt(snapshot, [a])).toMatch(/gary-mastermind[\s\S]*`src\/a\.ts`/);
  });
});

describe("reviewing a task with a serious problem", () => {
  const withProblem = (policy?: string) =>
    project({ task_findings: { T004: [finding("one"), finding("two")] } }, policy);

  it("merges only with a reason, for exactly the problems shown", async () => {
    const snapshot = withProblem();
    const merged = { ...snapshot.tasks.find((t) => t.task_id === "T004")!, status: "done" };
    const { user, callsTo } = await open("4", snapshot, { approve_task: () => merged });
    expect(screen.queryByRole("button", { name: "Approve & Merge" })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Merge anyway…" }));
    const dialog = within(screen.getByRole("dialog", { name: "Merge anyway: T004" }));
    await user.click(dialog.getByRole("button", { name: "Merge anyway" }));
    expect(dialog.getByText(/Say why this can be merged/)).toBeTruthy();
    expect(callsTo("approve_task")).toEqual([]);

    await user.type(dialog.getByRole("textbox"), "internal demo");
    await user.click(dialog.getByRole("button", { name: "Merge anyway" }));
    await screen.findByText(/All clear/);
    expect(callsTo("approve_task")).toEqual([
      {
        task_id: "T004",
        notes: null,
        accept_risk: { reason: "internal demo", finding_ids: ["one", "two"] },
      },
    ]);
  });

  it("can go back to the worker with the problems filled in", async () => {
    const snapshot = withProblem();
    const back = { ...snapshot.tasks.find((t) => t.task_id === "T004")!, status: "ready" };
    const { user, callsTo } = await open("4", snapshot, { reject_task: () => back });
    await user.click(screen.getByRole("button", { name: "Send back to fix" }));
    await user.click(screen.getByRole("button", { name: "Confirm Reject" }));
    await waitFor(() => expect(callsTo("reject_task")).toHaveLength(1));
    expect(callsTo("reject_task")[0].notes).toMatch(/Problem one, in `src\/one\.ts:18`[\s\S]*two/);
  });

  it("only warns when the person chose that", async () => {
    const { user } = await open("4", withProblem("warn"));
    await user.click(screen.getByRole("button", { name: "Approve & Merge" }));
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByText(/2 serious security problems still open/)).toBeTruthy();
    expect(dialog.getByRole("button", { name: "Confirm Approve & Merge" })).toBeTruthy();
  });
});

describe("home", () => {
  const ids = (s: DesktopSnapshot) => computeNextActions(s).map((a) => a.id);

  it("points to serious problems and to a check that never ran", () => {
    expect(ids(project({ findings: [finding("a")] }))).toContain("security");
    expect(ids(project({ findings: [finding("a", { severity: "should_fix" })] }))).not.toContain(
      "security",
    );
    expect(ids(project({ scanned_at: null }))).toContain("security");
  });
});
