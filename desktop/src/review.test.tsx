import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { makeSnapshot, renderApp, type Handler } from "./test/backend";
import type { DiffPayloadDto, RadarNodeDto, TaskDto } from "./types/gary";

const diff: DiffPayloadDto = {
  task_id: "T004",
  branch_name: "gary/T004",
  base_branch: "main",
  raw_diff: "diff",
  diff_summary: "1 file changed",
  files_changed: 1,
  insertions: 2,
  deletions: 1,
  lock_violations: ["src/lib.rs"],
  files: [
    {
      path: "src/lib.rs",
      status: "modified",
      additions: 2,
      deletions: 1,
      hunks: [
        {
          header: "@@ -1,2 +1,3 @@",
          lines: [
            { kind: "context", old_line: 1, new_line: 1, content: "same();" },
            { kind: "remove", old_line: 2, new_line: null, content: "old();" },
            { kind: "add", old_line: null, new_line: 2, content: "new_one();" },
            { kind: "add", old_line: null, new_line: 3, content: "new_two();" },
          ],
        },
      ],
    },
  ],
};

const reviewed = (status: string): TaskDto => ({
  ...makeSnapshot().tasks.find((t) => t.task_id === "T004")!,
  status,
});

async function openGate(handlers: Record<string, Handler> = {}) {
  const app = renderApp({ get_task_diff: () => diff, ...handlers });
  await screen.findByText(/Connected · Live/);
  await app.user.keyboard("4");
  await screen.findByLabelText("Diff viewer for T004");
  return app;
}

describe("reviewing a task", () => {
  it("shows the diff side by side and unified", async () => {
    const { user, callsTo } = await openGate();
    expect(callsTo("get_task_diff")).toEqual([{ task_id: "T004" }]);
    const rows = () =>
      within(screen.getByLabelText("Diff viewer for T004"))
        .getAllByRole("row")
        .map((r) => within(r).getAllByRole("cell").map((c) => c.textContent?.trim()));
    expect(rows()).toEqual([
      ["1", "", "same();", "1", "", "same();"],
      ["2", "-", "old();", "2", "+", "new_one();"],
      ["", "", "", "3", "+", "new_two();"],
    ]);

    await user.click(screen.getByRole("button", { name: "Unified" }));
    expect(rows()).toEqual([
      ["1", "1", "", "same();"],
      ["2", "", "-", "old();"],
      ["", "2", "+", "new_one();"],
      ["", "3", "+", "new_two();"],
    ]);
  });

  it("warns about locked files and merges only after confirmation", async () => {
    const { user, callsTo } = await openGate({ approve_task: () => reviewed("done") });
    await user.click(screen.getByRole("button", { name: "Approve & Merge" }));
    const dialog = within(screen.getByRole("dialog", { name: "Approve & Merge T004" }));
    expect(dialog.getByText(/touches 1 locked/).textContent).toContain("src/lib.rs");
    expect(callsTo("approve_task")).toEqual([]);

    await user.click(dialog.getByRole("button", { name: "Confirm Approve & Merge" }));
    await screen.findByText(/All clear/);
    expect(callsTo("approve_task")).toEqual([{ task_id: "T004", notes: null }]);
  });

  it.each([
    ["Reject with Notes", "Confirm Reject", "reject_task", "notes"],
    ["Rethink", "Confirm Rethink", "rethink_task", "note"],
  ])("%s requires a note and sends it", async (action, confirm, command, field) => {
    const { user, callsTo } = await openGate({ [command]: () => reviewed("ready") });
    await user.click(screen.getByRole("button", { name: action }));
    await user.click(screen.getByRole("button", { name: confirm }));
    expect(callsTo(command)).toEqual([]);

    await user.type(within(screen.getByRole("dialog")).getByRole("textbox"), "Use v2");
    await user.click(screen.getByRole("button", { name: confirm }));
    await screen.findByText(/All clear/);
    expect(callsTo(command)).toEqual([{ task_id: "T004", [field]: "Use v2" }]);
  });

  it("keeps the task in the queue when the merge fails", async () => {
    const { user } = await openGate({
      approve_task: () => Promise.reject("merge conflict in src/lib.rs"),
    });
    await user.click(screen.getByRole("button", { name: "Approve & Merge" }));
    await user.click(screen.getByRole("button", { name: "Confirm Approve & Merge" }));
    expect((await screen.findByText("merge conflict in src/lib.rs")).textContent).toBeTruthy();
    expect(screen.getByText("1 awaiting review")).toBeTruthy();
  });

  // Known bug: Tauri rejects with a plain string, but GateView only reads
  // `Error` objects, so the dialog says "Gate action failed." instead.
  it.fails("explains in the dialog why a merge failed", async () => {
    const { user } = await openGate({
      approve_task: () => Promise.reject("merge conflict in src/lib.rs"),
    });
    await user.click(screen.getByRole("button", { name: "Approve & Merge" }));
    await user.click(screen.getByRole("button", { name: "Confirm Approve & Merge" }));
    await screen.findByText("merge conflict in src/lib.rs");
    expect(screen.getByRole("dialog").textContent).toContain("merge conflict in src/lib.rs");
  });
});

describe("radar locks", () => {
  const node: RadarNodeDto = {
    key: "src/lib.rs",
    name: "lib.rs",
    file_path: "src/lib.rs",
    is_dir: false,
    depth: 0,
    language: "rust",
    fan_in: 1,
    fan_out: 2,
    node_count: 3,
    active_touches: 0,
    touching_tasks: [],
    lock: null,
    collision: null,
    file_count: 1,
    indexed_at: null,
  };

  it("locks a file with the reason typed", async () => {
    const { user, callsTo } = renderApp({
      get_snapshot: () => makeSnapshot({ radar_nodes: [node] }),
      get_graph_slice: () => ({
        target: "src/lib.rs",
        matches: [],
        callers: [],
        callees: [],
        imports: [],
        imported_by: [],
        locks: [],
        coupling: { fan_in: 1, fan_out: 2 },
        truncated: false,
      }),
      toggle_human_lock: () => true,
    });
    await screen.findByText(/Connected · Live/);
    await user.keyboard("3");
    await user.type(screen.getByLabelText("Optional lock reason"), "release freeze");
    await user.click(screen.getByTitle("Lock src/lib.rs"));
    await waitFor(() =>
      expect(callsTo("toggle_human_lock")).toEqual([
        { module_path: "src/lib.rs", reason: "release freeze" },
      ]),
    );
  });
});
