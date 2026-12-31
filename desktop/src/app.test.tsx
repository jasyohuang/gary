import { act, screen, waitFor, within } from "@testing-library/react";
import { emit } from "@tauri-apps/api/event";
import { describe, expect, it, vi } from "vitest";
import { makeSnapshot, renderApp } from "./test/backend";
import type { TakeoverRequestDto } from "./types/gary";

const TABS = [
  ["1", "Home"],
  ["2", "Tasks"],
  ["3", "Files"],
  ["4", "Review"],
  ["5", "Security"],
  ["6", "Map"],
] as const;

const activeTab = () =>
  within(screen.getByRole("navigation", { name: "Primary" }))
    .getAllByRole("button")
    .find((b) => b.getAttribute("aria-current") === "page")?.textContent;

const ready = () => screen.findByText(/Connected · Live/);

describe("starting up", () => {
  it("shows an error and recovers when the retry works", async () => {
    let attempts = 0;
    const { user } = renderApp({
      get_snapshot: () =>
        ++attempts === 1 ? Promise.reject("database is locked") : makeSnapshot(),
    });
    expect((await screen.findByRole("alert")).textContent).toContain("database is locked");
    await user.click(screen.getByRole("button", { name: "Retry Connection" }));
    await ready();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("opens a repository from the start screen", async () => {
    const { user, callsTo } = renderApp({
      get_snapshot: () => Promise.reject("no active project"),
      init_project: () => makeSnapshot(),
    });
    const open = await screen.findByRole("button", { name: "Open" });
    await user.click(open);
    expect(screen.getByText("Enter an absolute path to a Git repository.")).toBeTruthy();
    expect(callsTo("init_project")).toEqual([]);

    await user.type(screen.getByLabelText("Repository path"), "  /work/demo ");
    await user.click(screen.getByRole("button", { name: "Inside" }));
    await user.click(open);
    await ready();
    expect(callsTo("init_project")).toEqual([{ repo_path: "/work/demo", mode: "local" }]);
  });

  it("opens the folder picked in the system dialog", async () => {
    let picked: string | null = null;
    const { user, callsTo } = renderApp({
      get_snapshot: () => makeSnapshot({ repo_root: "", tasks: [] }),
      pick_folder: () => picked,
      init_project: () => makeSnapshot(),
    });
    const choose = await screen.findByRole("button", { name: /Choose a project folder/ });
    expect(screen.getByRole("heading", { name: "Welcome to Gary" })).toBeTruthy();
    await user.click(choose);
    expect(callsTo("init_project")).toEqual([]);

    picked = "/work/demo";
    await user.click(choose);
    await ready();
    expect(callsTo("init_project")).toEqual([{ repo_path: "/work/demo", mode: "global" }]);
  });

  it("redraws when the backend pushes a new snapshot", async () => {
    renderApp();
    expect((await screen.findByText(/tasks · /)).textContent).toBe("3 tasks · 1 locks");
    await act(() => emit("gary://snapshot", makeSnapshot({ tasks: [], locks: [] })));
    expect(screen.getByText(/tasks · /).textContent).toBe("0 tasks · 0 locks");
  });
});

describe("every view renders", () => {
  const empty = makeSnapshot({
    blueprint_path: null,
    blueprint_content: null,
    tasks: [],
    sessions: [],
    locks: [],
    waves: [],
    counts: {},
    mastermind_log: [],
    plans: [],
    active_plan_id: null,
    projects: [],
  });

  it.each([
    ["a busy project", makeSnapshot()],
    ["a brand-new project", empty],
  ])("for %s", async (_name, snapshot) => {
    const consoleError = vi.spyOn(console, "error");
    const { user } = renderApp({
      get_snapshot: () => snapshot,
      get_project_map: () => ({ page: "<p>map</p>", map: {} }),
    });
    await ready();
    for (const [key, label] of TABS) {
      await user.keyboard(key);
      expect(activeTab()).toContain(label);
      expect(screen.getByRole("main", { name: "Workspace view" }).childElementCount).toBe(1);
    }
    expect(consoleError).not.toHaveBeenCalled();
  });
});

describe("keyboard and preferences", () => {
  it("does not switch views while typing in a field", async () => {
    const { user } = renderApp();
    await ready();
    await user.keyboard("2");
    await user.type(screen.getByLabelText("Filter tasks"), "T003 4");
    expect(activeTab()).toContain("Tasks");
  });

  it("runs a command from the palette with the keyboard alone", async () => {
    const { user } = renderApp();
    await ready();
    await user.keyboard("{Control>}k{/Control}");
    await user.type(await screen.findByLabelText("Filter commands"), "go to review{Enter}");
    expect(screen.queryByRole("dialog", { name: "Command Palette" })).toBeNull();
    expect(activeTab()).toContain("Review");
  });

  it("remembers the theme across launches", async () => {
    const first = renderApp();
    await ready();
    await first.user.click(screen.getByRole("button", { name: "Switch to light theme" }));
    first.unmount();
    renderApp();
    await ready();
    expect(document.documentElement.dataset.theme).toBe("light");
  });
});

describe("settings", () => {
  it("saves the edited configuration", async () => {
    const { user, callsTo } = renderApp({ update_workflow_config: ({ config }) => config });
    await ready();
    await user.click(screen.getByRole("button", { name: "Open workflow settings" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Workflow Settings" }));
    await user.click(dialog.getByRole("radio", { name: /Mastermind Approve/ }));
    await user.click(dialog.getByRole("button", { name: "Remove Codex" }));
    await user.type(dialog.getByLabelText("Preferred LLMs / CLIs"), "OpenCode");
    await user.click(dialog.getByRole("button", { name: "Save Changes" }));

    await waitFor(() =>
      expect(screen.queryByRole("dialog", { name: "Workflow Settings" })).toBeNull(),
    );
    expect(callsTo("update_workflow_config")).toEqual([
      {
        config: {
          ...makeSnapshot().workflow_config,
          merge_policy: "mastermind_approve",
          preferred_llms: ["Claude Code", "OpenCode"],
        },
      },
    ]);
  });

  it("stays open with the reason when saving fails", async () => {
    const { user } = renderApp({
      update_workflow_config: () => Promise.reject("config is read-only"),
    });
    await ready();
    await user.click(screen.getByRole("button", { name: "Open workflow settings" }));
    const dialog = within(await screen.findByRole("dialog", { name: "Workflow Settings" }));
    await user.click(dialog.getByRole("button", { name: "Save Changes" }));
    expect((await dialog.findByRole("alert")).textContent).toBe("config is read-only");
  });
});

describe("mastermind takeover", () => {
  const request: TakeoverRequestDto = {
    request_id: 7,
    challenger_session_id: "sess-new-1",
    challenger_client: "Codex",
    challenger_model: "gpt",
    current_session_id: "sess-old-1",
    current_client: "Claude Code",
    current_model: "opus",
    reason: "previous session is stuck",
    status: "pending",
    created_at: Date.now(),
    decided_at: null,
  };

  it.each([
    ["Approve Handover", "approve_takeover"],
    ["Deny Handover", "deny_takeover"],
  ])("%s sends the decision and closes the request", async (button, command) => {
    const { user, callsTo } = renderApp({
      get_snapshot: () => makeSnapshot({ pending_takeover: request }),
      [command]: () => ({ ...request, status: "decided" }),
    });
    await user.click(await screen.findByRole("button", { name: button }));
    await waitFor(() => expect(screen.queryByText("Mastermind Takeover Requested")).toBeNull());
    expect(callsTo(command)).toEqual([{ request_id: 7 }]);
  });

  it("can be put off without deciding", async () => {
    const { user, callsTo } = renderApp({
      get_snapshot: () => makeSnapshot({ pending_takeover: request }),
    });
    await user.click(await screen.findByRole("button", { name: "Decide Later" }));
    expect(screen.queryByRole("dialog", { name: "Mastermind Handover Request" })).toBeNull();
    expect(screen.getByText("Mastermind Takeover Requested")).toBeTruthy();
    expect(callsTo("approve_takeover").concat(callsTo("deny_takeover"))).toEqual([]);
  });
});
