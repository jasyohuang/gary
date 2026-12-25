import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { computeNextActions } from "./lib/nextActions";
import { buildTaskMap, countStages, modulesOverlap, waitingReason } from "./lib/tasks";
import { makeSnapshot, renderApp } from "./test/backend";
import type { TaskDto } from "./types/gary";

const base = makeSnapshot().tasks[0];
const task = (id: string, status: string, extra: Partial<TaskDto> = {}): TaskDto => ({
  ...base,
  task_id: id,
  title: `Task ${id}`,
  status,
  depends_on: [],
  modules: [],
  attempts: [],
  overlaps_with: [],
  plan_id: "P002",
  ...extra,
});

const tasks = [
  task("T001", "done"),
  task("T002", "in_progress", { modules: ["src/cart/"] }),
  task("T003", "review"),
  task("T004", "ready", { depends_on: ["T001"] }),
  task("T005", "ready", { depends_on: ["T003"] }),
  task("T006", "ready", { modules: ["src/cart/badge.ts"], overlaps_with: ["T002"] }),
  task("T007", "orphaned"),
  task("T008", "blocked"),
];
const project = makeSnapshot({
  tasks,
  waves: [
    {
      wave_number: 1,
      mode: "parallel",
      task_ids: tasks.map((t) => t.task_id),
      blocked_by_waves: [],
      overlaps: [],
    },
  ],
  collisions: [],
  pending_takeover: null,
});

describe("what a task needs next", () => {
  const map = buildTaskMap(tasks);

  it("separates tasks that can start from ones that wait or are stuck", () => {
    expect(countStages(tasks, map)).toEqual({
      done: 1,
      in_progress: 1,
      review: 1,
      ready: 1,
      blocked: 2,
      orphaned: 2,
    });
  });

  it("says why a task is not moving", () => {
    expect(waitingReason(tasks[3], map)).toBeNull();
    expect(waitingReason(tasks[4], map)).toBe("Waiting for T003");
    expect(waitingReason(tasks[5], map)).toBe("Changes the same files as T002");
    expect(waitingReason(tasks[7], map)).toContain("Sent back three times");
  });

  it("treats a folder as covering the files inside it", () => {
    expect(modulesOverlap(tasks[1], tasks[5])).toBe(true);
    expect(modulesOverlap(tasks[1], task("T009", "ready", { modules: ["src/cart.ts"] }))).toBe(
      false,
    );
  });
});

describe("home", () => {
  it("lists what is waiting on the person, most urgent first", () => {
    const ids = computeNextActions(project).map((a) => a.id);
    expect(ids.slice(0, 4)).toEqual(["stuck-T007", "stuck-T008", "review-T003", "start-T004"]);
    expect(ids.some((id) => id.includes("T005") || id.includes("T006"))).toBe(false);
  });

  it("opens the review of the task on the card", async () => {
    const { user } = renderApp({
      get_snapshot: () => project,
      get_task_diff: () => Promise.reject("not needed here"),
    });
    await user.click(await screen.findByRole("button", { name: "Review changes" }));
    expect(screen.getByText("1 awaiting review")).toBeTruthy();
  });

  it("walks a new project through its first steps", async () => {
    renderApp({ get_snapshot: () => makeSnapshot({ tasks: [], plans: [] }) });
    expect(await screen.findByRole("button", { name: "Copy planning prompt" })).toBeTruthy();
    expect(screen.queryByText("What needs you now", { selector: "h2" })).toBeNull();
  });
});

describe("tasks view", () => {
  it("shows the board, the plan and the dependencies in one place", async () => {
    const { user } = renderApp({ get_snapshot: () => project });
    await screen.findByText(/Connected · Live/);
    await user.keyboard("2");
    const card = document.querySelector<HTMLElement>('[data-task-id="T006"]')!;
    expect(within(card).getByText("Changes the same files as T002")).toBeTruthy();

    for (const layout of ["Plan", "Dependencies", "Board"]) {
      await user.click(screen.getByRole("tab", { name: layout }));
      await waitFor(() =>
        expect(screen.getByRole("tab", { name: layout }).getAttribute("aria-selected")).toBe(
          "true",
        ),
      );
      expect(screen.getAllByText("Task T004").length).toBeGreaterThan(0);
    }
  });
});
