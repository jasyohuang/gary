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
    expect(callsTo("approve_task")).toEqual([{ task_id: "T004", notes: null, accept_risk: null }]);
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

  it("says why a merge failed and keeps the task in the queue", async () => {
    const { user } = await openGate({
      approve_task: () => Promise.reject("merge conflict in src/lib.rs"),
    });
    await user.click(screen.getByRole("button", { name: "Approve & Merge" }));
    await user.click(screen.getByRole("button", { name: "Confirm Approve & Merge" }));
    const dialog = within(screen.getByRole("dialog", { name: "Approve & Merge T004" }));
    expect(await dialog.findByText("merge conflict in src/lib.rs")).toBeTruthy();
    expect(screen.getByText("1 awaiting review")).toBeTruthy();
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

  it("shows one task and a count when several change the same file", async () => {
    const { user } = renderApp({
      get_snapshot: () =>
        makeSnapshot({
          radar_nodes: [
            { ...node, active_touches: 3, touching_tasks: ["T001", "T002", "T003"] },
          ],
        }),
      get_graph_slice: () => Promise.reject("not indexed"),
    });
    await screen.findByText(/Connected · Live/);
    await user.keyboard("3");
    const cell = await screen.findByTitle("T001, T002, T003");
    expect(cell.textContent).toBe("T001+2");
  });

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

  const lock = (lock_id: number, module_path: string, locked_by: string) => ({
    lock_id,
    module_path,
    owner_session_id: null,
    task_id: null,
    locked_by,
    reason: `reason ${lock_id}`,
    expires_at: null,
    created_at: 0,
  });

  const renderLocked = async (...locks: ReturnType<typeof lock>[]) => {
    const app = renderApp({
      get_snapshot: () => makeSnapshot({ locks, radar_nodes: [{ ...node, lock: locks[0] }] }),
      get_graph_slice: () => Promise.reject("not indexed"),
      release_locks: () => null,
    });
    await screen.findByText(/Connected · Live/);
    await app.user.keyboard("3");
    await app.user.click(await screen.findByTitle("Unlock src/lib.rs"));
    return app;
  };

  it("unlocks your own lock at once", async () => {
    const { callsTo } = await renderLocked(lock(7, "src/lib.rs", "human"));
    await waitFor(() => expect(callsTo("release_locks")).toEqual([{ lock_ids: [7] }]));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("shows a folder's and the mastermind's locks before releasing them", async () => {
    const { user, callsTo } = await renderLocked(
      lock(1, "src", "human"),
      lock(2, "src/lib.rs", "mastermind"),
      lock(3, "src/lib.rs.bak", "mastermind"),
    );
    const dialog = within(await screen.findByRole("dialog"));
    expect(dialog.getAllByRole("listitem").map((li) => li.textContent)).toEqual([
      "src (the whole folder), locked by youreason 1",
      "src/lib.rs, locked by the mastermindreason 2",
    ]);
    expect(callsTo("release_locks")).toEqual([]);
    await user.click(dialog.getByRole("button", { name: "Unlock" }));
    await waitFor(() => expect(callsTo("release_locks")).toEqual([{ lock_ids: [1, 2] }]));
    // The old bug: unlocking added a second, human lock.
    expect(callsTo("toggle_human_lock")).toEqual([]);
  });

  it("keeps the lock when cancelled", async () => {
    const { user, callsTo } = await renderLocked(lock(2, "src/lib.rs", "mastermind"));
    await user.click(await screen.findByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(callsTo("release_locks")).toEqual([]);
  });
});
