import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AcceptRiskDto,
  CliUpdateResultDto,
  DesktopSnapshot,
  DiffPayloadDto,
  GraphSliceDto,
  ProjectEntryDto,
  ProjectMapDto,
  SecurityFindingDto,
  StarterPromptDto,
  TakeoverRequestDto,
  TaskDto,
  UpdateCheckDto,
  UpdateProgressDto,
  WorkflowConfigDto,
} from "../types/gary";

export function isTauriRuntime(): boolean {
  if (typeof window === "undefined") return false;
  const win = window as unknown as Record<string, unknown>;
  return "__TAURI_INTERNALS__" in win && Boolean(win.__TAURI_INTERNALS__);
}

export function createMockSnapshot(): DesktopSnapshot {
  const now = Date.now();
  return {
    generated_at: now,
    project_name: "G.A.R.Y. (Preview)",
    repo_root: "/Users/preview/Projects/GARY",
    repo_hash: "6be5fdd4226005f2",
    store_mode: "global",
    blueprint_path: "docs/BLUEPRINT.md",
    blueprint_content: [
      "# G.A.R.Y. Desktop Cockpit Blueprint",
      "",
      "## Vision",
      "Real-time Watchtower cockpit for multi-agent software engineering.",
      "",
      "## Architecture",
      "- **Backend:** Tauri v2 + Rust `gary` core library & SQLite WAL store",
      "- **Frontend:** React 19 + TypeScript live snapshot stream (`gary://snapshot`)",
      "- **Safety:** Tree-sitter CodeGraph collision radar & pre-commit module locks",
    ].join("\n"),
    tasks: [
      {
        task_id: "T001",
        title: "Bootstrap Tauri v2 workspace & IPC types",
        spec: "Scaffold desktop/ workspace and mirrored DTO structs.",
        acceptance_criteria: "cargo check and npm run build succeed.",
        status: "done",
        depends_on: [],
        modules: ["desktop/src-tauri/src/types.rs", "desktop/src/types/gary.ts"],
        assigned_session_id: "sess-worker-1",
        worktree_path: null,
        branch_name: "gary/T001",
        priority: 300,
        wave: 1,
        attempts: [],
        created_at: now - 3600_000,
        updated_at: now - 1800_000,
        plan_id: "P001",
      },
      {
        task_id: "T003",
        title: "Build frontend shell, Home view, and Project Switcher",
        spec: "Implement useGary hook and shell UI components.",
        acceptance_criteria: "npm run build succeeds with zero TypeScript errors.",
        status: "in_progress",
        depends_on: ["T001"],
        modules: [
          "desktop/src/hooks/useGary.ts",
          "desktop/src/components/HomeView.tsx",
        ],
        assigned_session_id: "sess-worker-2",
        worktree_path: "/tmp/gary/worktrees/T003",
        branch_name: "gary/T003",
        priority: 200,
        wave: 2,
        attempts: [],
        created_at: now - 1500_000,
        updated_at: now - 120_000,
        plan_id: "P002",
      },
      {
        task_id: "T004",
        title: "Build Tasks, Files, Review, DiffViewer, and GraphExplorer views",
        spec: "Implement Kanban board, CodeGraph radar, and review gate.",
        acceptance_criteria: "All views render snapshot data cleanly.",
        status: "review",
        depends_on: ["T001"],
        modules: [
          "desktop/src/components/BoardView.tsx",
          "desktop/src/components/ReviewView.tsx",
        ],
        assigned_session_id: "sess-worker-3",
        worktree_path: "/tmp/gary/worktrees/T004",
        branch_name: "gary/T004",
        priority: 200,
        wave: 2,
        attempts: [],
        created_at: now - 1400_000,
        updated_at: now - 60_000,
        plan_id: "P002",
      },
    ],
    sessions: [
      {
        session_id: "sess-mastermind-1",
        client_name: "Claude Code",
        client_version: "2.1",
        model: "claude-opus-4-6",
        pid: 41200,
        ppid: 41180,
        role: "mastermind",
        status: "active",
        current_task_id: null,
        started_at: now - 3600_000,
        last_seen: now - 5_000,
        proc_start_time: now - 3600_000,
        is_alive: true,
        last_completed_task_id: null,
        completed_tasks_count: 0,
      },
      {
        session_id: "sess-worker-1",
        client_name: "Claude Code",
        client_version: "2.1",
        model: "claude-sonnet-4-6",
        pid: 74100,
        ppid: 74050,
        role: "worker",
        status: "idle",
        current_task_id: null,
        started_at: now - 3600_000,
        last_seen: now - 120_000,
        proc_start_time: now - 3600_000,
        is_alive: true,
        last_completed_task_id: "T001",
        completed_tasks_count: 1,
      },
      {
        session_id: "sess-worker-2",
        client_name: "Antigravity",
        client_version: "1.0",
        model: "gary-desktop-shell-ui",
        pid: 74736,
        ppid: 74685,
        role: "worker",
        status: "working",
        current_task_id: "T003",
        started_at: now - 900_000,
        last_seen: now - 2_000,
        proc_start_time: now - 900_000,
        is_alive: true,
        last_completed_task_id: null,
        completed_tasks_count: 0,
      },
      {
        session_id: "sess-worker-3",
        client_name: "Codex",
        client_version: "0.9",
        model: "gpt-5.3-codex",
        pid: 75112,
        ppid: 75001,
        role: "worker",
        status: "idle",
        current_task_id: "T004",
        started_at: now - 1200_000,
        last_seen: now - 45_000,
        proc_start_time: now - 1200_000,
        is_alive: true,
        last_completed_task_id: null,
        completed_tasks_count: 0,
      },
    ],
    locks: [
      {
        lock_id: 1,
        module_path: "src",
        owner_session_id: "sess-mastermind-1",
        task_id: null,
        locked_by: "mastermind",
        reason: "Keep core library untouched while building desktop cockpit",
        expires_at: null,
        created_at: now - 3600_000,
      },
    ],
    waves: [
      {
        wave_number: 1,
        mode: "serial",
        task_ids: ["T001"],
        blocked_by_waves: [],
      },
      {
        wave_number: 2,
        mode: "parallel",
        task_ids: ["T003", "T004"],
        blocked_by_waves: [1],
      },
    ],
    radar_nodes: [],
    collisions: [],
    counts: {
      ready: 0,
      in_progress: 1,
      review: 1,
      done: 1,
      orphaned: 0,
    },
    pet: {
      name: "Gary",
      xp: 35,
      level: 2,
      xp_for_next_level: 100,
      happiness: 85,
      hunger: 75,
      hat_index: 1,
      hat_id: "leaf",
      hat_emoji: "🌿",
      unlocked_hat_count: 3,
      tasks_celebrated: 4,
      last_interaction_ms: now - 120_000,
    },
    workflow_config: {
      review_mode: "human_triggered",
      merge_policy: "tui_gate",
      max_parallel_workers: 2,
      preferred_llms: ["Claude Code", "Codex"],
      test_command: "cargo test",
      project_notes: "Browser preview fallback snapshot (no Tauri runtime detected).",
      security_policy: "block",
    },
    mastermind_doc: {
      revision: 3,
      updated_by_session_id: "sess-mastermind-1",
      updated_by_model: "claude-opus-4-6",
      updated_at: now - 300_000,
      project_goal: "Ship G.A.R.Y. Desktop Cockpit with Watchtower telemetry.",
      architecture_overview: "Tauri v2 Rust backend + React 19 TypeScript frontend.",
      decisions: ["Mirror Rust DTOs 1:1 in desktop/src/types/gary.ts"],
      conventions: ["Use semantic gary-* CSS class names"],
      dispatch_mode: "parallel",
      current_phase: "Wave 2 — Frontend Shell & Feature Views",
      completed_summary: "T001 scaffolding merged.",
      open_questions: [],
      next_steps: [
        "Verify T003 shell components build cleanly",
        "Integrate App.tsx and global theme in T005",
      ],
      risks_and_constraints: ["Keep src/ locked during desktop UI build"],
      takeover_notes: "",
    },
    mastermind_log: [
      {
        entry_id: 1,
        session_id: "sess-mastermind-1",
        model: "claude-opus-4-6",
        event_kind: "sync",
        from_session_id: null,
        from_model: null,
        summary: "Planned Wave 2 frontend tasks T003 and T004.",
        doc_revision: 3,
        created_at: now - 300_000,
      },
    ],
    pending_takeover: null,
    projects: [
      {
        repo_hash: "6be5fdd4226005f2",
        path: "/Users/preview/Projects/GARY",
        name: "G.A.R.Y. (Preview)",
        mode: "global",
        last_opened_ms: now,
        is_active: true,
      },
    ],
    plans: [
      {
        plan_id: "P002",
        title: "Desktop Cockpit Views",
        goal: "Ship the Home, Tasks, Files, and Review views.",
        status: "active",
        blueprint_path: "docs/BLUEPRINT.md",
        created_by_session_id: "sess-mastermind-1",
        created_at: now - 1800_000,
        updated_at: now - 60_000,
        completed_at: null,
        total_tasks: 2,
        done_tasks: 0,
        in_progress_tasks: 1,
        review_tasks: 1,
        ready_tasks: 0,
        blocked_or_orphaned_tasks: 0,
        percent_done: 0,
      },
      {
        plan_id: "P001",
        title: "Tauri v2 Bootstrap",
        goal: "Scaffold desktop workspace and mirrored IPC types.",
        status: "completed",
        blueprint_path: "docs/BLUEPRINT.md",
        created_by_session_id: "sess-mastermind-1",
        created_at: now - 3600_000,
        updated_at: now - 1800_000,
        completed_at: now - 1800_000,
        total_tasks: 1,
        done_tasks: 1,
        in_progress_tasks: 0,
        review_tasks: 0,
        ready_tasks: 0,
        blocked_or_orphaned_tasks: 0,
        percent_done: 100,
      },
    ],
    active_plan_id: "P002",
    security: {
      scanned_at: now - 120_000,
      files: 214,
      findings: [
        {
          finding_id: "3f9a1c0b7e22",
          source: "gary",
          severity: "should_fix",
          title: "Any website can call this server",
          why: "Another site can read answers meant for your users.",
          fix: "List the addresses of your own sites instead of allowing all of them.",
          owasp: "A02",
          file_path: "src/server.ts",
          line: 18,
          snippet: 'app.use(cors({ origin: "*" }));',
          task_id: null,
          from_before: true,
          ignored_reason: null,
        },
      ],
      task_findings: {},
      reviewed_tasks: ["T004"],
      fixed_count: 3,
      needs: ["People sign in with a password", "Stores names and addresses"],
      checks: [
        { id: "secrets", title: "Passwords and keys", state: "ok", detail: "214 files" },
        {
          id: "code",
          title: "Dangerous code",
          state: "ok",
          detail: "Common mistakes in TypeScript, Rust",
        },
        {
          id: "settings",
          title: "Risky settings",
          state: "ok",
          detail: "Open databases, sharing with every website, debug mode",
        },
        {
          id: "packages",
          title: "Known flaws in packages",
          state: "none",
          detail: "Install OSV-Scanner to check this offline",
        },
        { id: "review", title: "Review by AI", state: "none", detail: "0 of 1 merged task" },
        {
          id: "running",
          title: "The running app",
          state: "none",
          detail:
            "Not checked by Gary. Have an expert test it before you store sensitive data or take payments",
        },
      ],
      can_update_list: false,
    },
  };
}

function recomputeCounts(tasks: TaskDto[]): Record<string, number> {
  const counts: Record<string, number> = {
    ready: 0,
    in_progress: 0,
    review: 0,
    done: 0,
    orphaned: 0,
  };
  for (const task of tasks) {
    counts[task.status] = (counts[task.status] ?? 0) + 1;
  }
  return counts;
}

export interface UseGaryResult {
  snapshot: DesktopSnapshot | null;
  loading: boolean;
  error: string | null;
  isTauri: boolean;
  clearError: () => void;
  refreshSnapshot: () => Promise<DesktopSnapshot>;
  listProjects: () => Promise<ProjectEntryDto[]>;
  selectProject: (repoPath: string) => Promise<DesktopSnapshot>;
  initProject: (repoPath: string, mode?: "global" | "local") => Promise<DesktopSnapshot>;
  pickFolder: () => Promise<string | null>;
  getGraphSlice: (target: string, depth?: number) => Promise<GraphSliceDto>;
  getTaskDiff: (taskId: string) => Promise<DiffPayloadDto>;
  getProjectMap: () => Promise<ProjectMapDto>;
  approveTask: (
    taskId: string,
    notes?: string | null,
    acceptRisk?: AcceptRiskDto | null,
  ) => Promise<TaskDto>;
  rejectTask: (taskId: string, notes: string) => Promise<TaskDto>;
  rethinkTask: (taskId: string, note: string) => Promise<TaskDto>;
  toggleHumanLock: (modulePath: string, reason?: string | null) => Promise<boolean>;
  releaseLocks: (lockIds: number[]) => Promise<void>;
  reindexGraph: () => Promise<DesktopSnapshot>;
  checkSecurity: () => Promise<DesktopSnapshot>;
  updateFlawList: () => Promise<DesktopSnapshot>;
  ignoreFinding: (findingId: string, reason: string) => Promise<void>;
  unignoreFinding: (findingId: string) => Promise<void>;
  updateWorkflowConfig: (config: WorkflowConfigDto) => Promise<WorkflowConfigDto>;
  getStarterPrompt: (taskId: string) => Promise<StarterPromptDto>;
  approveTakeover: (requestId: number) => Promise<TakeoverRequestDto>;
  denyTakeover: (requestId: number) => Promise<TakeoverRequestDto>;
  updateInfo: UpdateCheckDto | null;
  checkingUpdate: boolean;
  updatingCli: boolean;
  installingUpdate: boolean;
  updateProgress: UpdateProgressDto | null;
  checkForUpdates: (options?: { silent?: boolean }) => Promise<UpdateCheckDto | null>;
  openExternalUrl: (url: string) => Promise<void>;
  updateGaryCli: () => Promise<CliUpdateResultDto>;
  installDesktopUpdate: (includeCli?: boolean) => Promise<void>;
}

export function useGary(): UseGaryResult {
  const tauriAvailable = isTauriRuntime();
  const [snapshot, setSnapshot] = useState<DesktopSnapshot | null>(() =>
    tauriAvailable ? null : createMockSnapshot(),
  );
  const [loading, setLoading] = useState<boolean>(tauriAvailable);
  const [error, setError] = useState<string | null>(null);
  const [updateInfo, setUpdateInfo] = useState<UpdateCheckDto | null>(null);
  const [checkingUpdate, setCheckingUpdate] = useState<boolean>(false);
  const [updatingCli, setUpdatingCli] = useState<boolean>(false);
  const [installingUpdate, setInstallingUpdate] = useState<boolean>(false);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressDto | null>(null);

  const snapshotRef = useRef<DesktopSnapshot | null>(snapshot);
  snapshotRef.current = snapshot;

  const updateMockSnapshot = useCallback(
    (updater: (prev: DesktopSnapshot) => DesktopSnapshot): DesktopSnapshot => {
      const base = snapshotRef.current ?? createMockSnapshot();
      const next = updater({ ...base, generated_at: Date.now() });
      snapshotRef.current = next;
      setSnapshot(next);
      return next;
    },
    [],
  );

  const clearError = useCallback(() => {
    setError(null);
  }, []);

  const runIpc = useCallback(
    async <T,>(fn: () => Promise<T>): Promise<T> => {
      try {
        setError(null);
        return await fn();
      } catch (err) {
        const message = err instanceof Error ? err.message : String(err);
        setError(message);
        throw err instanceof Error ? err : new Error(message);
      }
    },
    [],
  );

  useEffect(() => {
    if (!tauriAvailable) {
      setLoading(false);
      return;
    }

    let cancelled = false;
    let unlisten: UnlistenFn | null = null;
    let unlistenProgress: UnlistenFn | null = null;

    async function bootstrap() {
      try {
        const initial = await invoke<DesktopSnapshot>("get_snapshot");
        if (!cancelled) {
          setSnapshot(initial);
          setError(null);
        }
      } catch (err) {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : String(err));
        }
      } finally {
        if (!cancelled) {
          setLoading(false);
        }
      }

      try {
        const fn = await listen<DesktopSnapshot>("gary://snapshot", (event) => {
          if (!cancelled) {
            setSnapshot(event.payload);
          }
        });
        if (cancelled) {
          fn();
        } else {
          unlisten = fn;
        }
      } catch (err) {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : String(err));
        }
      }

      try {
        const fnProgress = await listen<UpdateProgressDto>(
          "gary://update-progress",
          (event) => {
            if (!cancelled) {
              setUpdateProgress(event.payload);
            }
          },
        );
        if (cancelled) {
          fnProgress();
        } else {
          unlistenProgress = fnProgress;
        }
      } catch {
        // Non-fatal: progress bar will remain indeterminate if listener setup fails.
      }
    }

    void bootstrap();

    return () => {
      cancelled = true;
      if (unlisten) {
        unlisten();
      }
      if (unlistenProgress) {
        unlistenProgress();
      }
    };
  }, [tauriAvailable]);

  const refreshSnapshot = useCallback(async (): Promise<DesktopSnapshot> => {
    if (!tauriAvailable) {
      return updateMockSnapshot((prev) => prev);
    }
    return runIpc(async () => {
      const next = await invoke<DesktopSnapshot>("get_snapshot");
      setSnapshot(next);
      return next;
    });
  }, [tauriAvailable, runIpc, updateMockSnapshot]);

  const listProjects = useCallback(async (): Promise<ProjectEntryDto[]> => {
    if (!tauriAvailable) {
      const cur = snapshotRef.current ?? createMockSnapshot();
      return cur.projects;
    }
    return runIpc(() => invoke<ProjectEntryDto[]>("list_projects"));
  }, [tauriAvailable, runIpc]);

  const selectProject = useCallback(
    async (repoPath: string): Promise<DesktopSnapshot> => {
      if (!tauriAvailable) {
        return updateMockSnapshot((prev) => ({
          ...prev,
          repo_root: repoPath,
          projects: prev.projects.map((p) => ({
            ...p,
            is_active: p.path === repoPath,
          })),
        }));
      }
      return runIpc(async () => {
        const next = await invoke<DesktopSnapshot>("select_project", {
          repo_path: repoPath,
        });
        setSnapshot(next);
        return next;
      });
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const initProject = useCallback(
    async (
      repoPath: string,
      mode?: "global" | "local",
    ): Promise<DesktopSnapshot> => {
      const trimmedPath = repoPath.trim();
      const resolvedMode = mode ?? "global";
      if (!tauriAvailable) {
        if (!trimmedPath) {
          throw new Error("Repository path cannot be empty");
        }
        const segments = trimmedPath.split(/[\\/]/).filter(Boolean);
        const projectName = segments[segments.length - 1] ?? "repo";
        return updateMockSnapshot((prev) => {
          const existing = prev.projects.find((p) => p.path === trimmedPath);
          const repoHash =
            existing?.repo_hash ??
            `mock-${projectName.toLowerCase().replace(/[^a-z0-9]/g, "") || "repo"}`;
          const updatedProjects: ProjectEntryDto[] = [
            ...prev.projects
              .filter((p) => p.path !== trimmedPath)
              .map((p) => ({ ...p, is_active: false })),
            {
              repo_hash: repoHash,
              path: trimmedPath,
              name: projectName,
              mode: resolvedMode,
              last_opened_ms: Date.now(),
              is_active: true,
            },
          ];
          return {
            ...prev,
            project_name: projectName,
            repo_root: trimmedPath,
            repo_hash: repoHash,
            store_mode: resolvedMode,
            projects: updatedProjects,
          };
        });
      }
      return runIpc(async () => {
        const next = await invoke<DesktopSnapshot>("init_project", {
          repo_path: trimmedPath,
          mode: mode ?? null,
        });
        setSnapshot(next);
        return next;
      });
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const pickFolder = useCallback(
    async (): Promise<string | null> =>
      tauriAvailable ? runIpc(() => invoke<string | null>("pick_folder")) : null,
    [tauriAvailable, runIpc],
  );

  const getGraphSlice = useCallback(
    async (target: string, depth?: number): Promise<GraphSliceDto> => {
      if (!tauriAvailable) {
        return {
          target,
          matches: [],
          callers: [],
          callees: [],
          imports: [],
          imported_by: [],
          hop2: depth === 2 ? { callers: [], callees: [], imported_by: [] } : null,
          locks: [],
          coupling: { fan_in: 0, fan_out: 0 },
          truncated: false,
        };
      }
      return runIpc(() =>
        invoke<GraphSliceDto>("get_graph_slice", { target, depth }),
      );
    },
    [tauriAvailable, runIpc],
  );

  // Rejects without setting `error`: the Map view shows the problem itself.
  const getProjectMap = useCallback(async (): Promise<ProjectMapDto> => {
    if (!tauriAvailable) {
      throw new Error("The map needs the desktop app. In a terminal, run: gary map");
    }
    return invoke<ProjectMapDto>("get_project_map");
  }, [tauriAvailable]);

  const getTaskDiff = useCallback(
    async (taskId: string): Promise<DiffPayloadDto> => {
      if (!tauriAvailable) {
        return {
          task_id: taskId,
          branch_name: `gary/${taskId}`,
          base_branch: "main",
          raw_diff: "",
          diff_summary: "Preview mode: no git diff available.",
          files_changed: 0,
          insertions: 0,
          deletions: 0,
          files: [],
          lock_violations: [],
        };
      }
      return runIpc(() =>
        invoke<DiffPayloadDto>("get_task_diff", { task_id: taskId }),
      );
    },
    [tauriAvailable, runIpc],
  );

  const approveTask = useCallback(
    async (
      taskId: string,
      notes?: string | null,
      acceptRisk?: AcceptRiskDto | null,
    ): Promise<TaskDto> => {
      if (!tauriAvailable) {
        let updated: TaskDto | undefined;
        updateMockSnapshot((prev) => {
          const tasks = prev.tasks.map((t) => {
            if (t.task_id !== taskId) return t;
            updated = { ...t, status: "done", updated_at: Date.now() };
            return updated;
          });
          return {
            ...prev,
            tasks,
            counts: recomputeCounts(tasks),
          };
        });
        if (!updated) {
          throw new Error(`Task ${taskId} not found`);
        }
        return updated;
      }
      return runIpc(async () => {
        const task = await invoke<TaskDto>("approve_task", {
          task_id: taskId,
          notes: notes ?? null,
          accept_risk: acceptRisk ?? null,
        });
        setSnapshot((prev) => {
          if (!prev) return prev;
          const tasks = prev.tasks.map((t) =>
            t.task_id === task.task_id ? task : t,
          );
          return { ...prev, tasks, counts: recomputeCounts(tasks) };
        });
        return task;
      });
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const rejectTask = useCallback(
    async (taskId: string, notes: string): Promise<TaskDto> => {
      if (!tauriAvailable) {
        let updated: TaskDto | undefined;
        updateMockSnapshot((prev) => {
          const tasks = prev.tasks.map((t) => {
            if (t.task_id !== taskId) return t;
            updated = { ...t, status: "ready", updated_at: Date.now() };
            return updated;
          });
          return {
            ...prev,
            tasks,
            counts: recomputeCounts(tasks),
          };
        });
        if (!updated) {
          throw new Error(`Task ${taskId} not found`);
        }
        return updated;
      }
      return runIpc(async () => {
        const task = await invoke<TaskDto>("reject_task", {
          task_id: taskId,
          notes,
        });
        setSnapshot((prev) => {
          if (!prev) return prev;
          const tasks = prev.tasks.map((t) =>
            t.task_id === task.task_id ? task : t,
          );
          return { ...prev, tasks, counts: recomputeCounts(tasks) };
        });
        return task;
      });
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const rethinkTask = useCallback(
    async (taskId: string, note: string): Promise<TaskDto> => {
      if (!tauriAvailable) {
        let updated: TaskDto | undefined;
        updateMockSnapshot((prev) => {
          const tasks = prev.tasks.map((t) => {
            if (t.task_id !== taskId) return t;
            updated = { ...t, status: "orphaned", updated_at: Date.now() };
            return updated;
          });
          return {
            ...prev,
            tasks,
            counts: recomputeCounts(tasks),
          };
        });
        if (!updated) {
          throw new Error(`Task ${taskId} not found`);
        }
        return updated;
      }
      return runIpc(async () => {
        const task = await invoke<TaskDto>("rethink_task", {
          task_id: taskId,
          note,
        });
        setSnapshot((prev) => {
          if (!prev) return prev;
          const tasks = prev.tasks.map((t) =>
            t.task_id === task.task_id ? task : t,
          );
          return { ...prev, tasks, counts: recomputeCounts(tasks) };
        });
        return task;
      });
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const toggleHumanLock = useCallback(
    async (modulePath: string, reason?: string | null): Promise<boolean> => {
      if (!tauriAvailable) {
        let locked = false;
        updateMockSnapshot((prev) => {
          const existing = prev.locks.find(
            (l) => l.module_path === modulePath && l.locked_by === "human",
          );
          if (existing) {
            locked = false;
            return {
              ...prev,
              locks: prev.locks.filter((l) => l.lock_id !== existing.lock_id),
            };
          }
          locked = true;
          return {
            ...prev,
            locks: [
              ...prev.locks,
              {
                lock_id: Date.now(),
                module_path: modulePath,
                owner_session_id: null,
                task_id: null,
                locked_by: "human",
                reason: reason ?? "Locked from preview UI",
                expires_at: null,
                created_at: Date.now(),
              },
            ],
          };
        });
        return locked;
      }
      return runIpc(() =>
        invoke<boolean>("toggle_human_lock", {
          module_path: modulePath,
          reason: reason ?? null,
        }),
      );
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const releaseLocks = useCallback(
    async (lockIds: number[]): Promise<void> => {
      if (!tauriAvailable) {
        updateMockSnapshot((prev) => ({
          ...prev,
          locks: prev.locks.filter((l) => !lockIds.includes(l.lock_id)),
        }));
        return;
      }
      await runIpc(() => invoke<void>("release_locks", { lock_ids: lockIds }));
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const reindexGraph = useCallback(async (): Promise<DesktopSnapshot> => {
    if (!tauriAvailable) {
      return updateMockSnapshot((prev) => prev);
    }
    return runIpc(async () => {
      const next = await invoke<DesktopSnapshot>("reindex_graph");
      setSnapshot(next);
      return next;
    });
  }, [tauriAvailable, runIpc, updateMockSnapshot]);

  const checkSecurity = useCallback(async (): Promise<DesktopSnapshot> => {
    if (!tauriAvailable) {
      return updateMockSnapshot((prev) => ({
        ...prev,
        security: { ...prev.security, scanned_at: Date.now() },
      }));
    }
    return runIpc(async () => {
      const next = await invoke<DesktopSnapshot>("check_security");
      setSnapshot(next);
      return next;
    });
  }, [tauriAvailable, runIpc, updateMockSnapshot]);

  const updateFlawList = useCallback(async (): Promise<DesktopSnapshot> => {
    if (!tauriAvailable) return updateMockSnapshot((prev) => prev);
    return runIpc(async () => {
      const next = await invoke<DesktopSnapshot>("update_flaw_list");
      setSnapshot(next);
      return next;
    });
  }, [tauriAvailable, runIpc, updateMockSnapshot]);

  /** Show the choice at once; the next snapshot confirms it. */
  const markFinding = useCallback((findingId: string, reason: string | null) => {
    const mark = (list: SecurityFindingDto[]) =>
      list.map((f) => (f.finding_id === findingId ? { ...f, ignored_reason: reason } : f));
    return (prev: DesktopSnapshot): DesktopSnapshot => ({
      ...prev,
      security: {
        ...prev.security,
        findings: mark(prev.security.findings),
        task_findings: Object.fromEntries(
          Object.entries(prev.security.task_findings).map(([id, list]) => [id, mark(list)]),
        ),
      },
    });
  }, []);

  const ignoreFinding = useCallback(
    async (findingId: string, reason: string): Promise<void> => {
      const mark = markFinding(findingId, reason);
      if (!tauriAvailable) {
        updateMockSnapshot(mark);
        return;
      }
      await runIpc(() => invoke<void>("ignore_finding", { finding_id: findingId, reason }));
      setSnapshot((prev) => (prev ? mark(prev) : prev));
    },
    [tauriAvailable, runIpc, updateMockSnapshot, markFinding],
  );

  const unignoreFinding = useCallback(
    async (findingId: string): Promise<void> => {
      const mark = markFinding(findingId, null);
      if (!tauriAvailable) {
        updateMockSnapshot(mark);
        return;
      }
      await runIpc(() => invoke<void>("unignore_finding", { finding_id: findingId }));
      setSnapshot((prev) => (prev ? mark(prev) : prev));
    },
    [tauriAvailable, runIpc, updateMockSnapshot, markFinding],
  );

  const updateWorkflowConfig = useCallback(
    async (config: WorkflowConfigDto): Promise<WorkflowConfigDto> => {
      if (!tauriAvailable) {
        updateMockSnapshot((prev) => ({
          ...prev,
          workflow_config: config,
        }));
        return config;
      }
      return runIpc(async () => {
        const updated = await invoke<WorkflowConfigDto>(
          "update_workflow_config",
          { config },
        );
        setSnapshot((prev) =>
          prev ? { ...prev, workflow_config: updated } : prev,
        );
        return updated;
      });
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const getStarterPrompt = useCallback(
    async (taskId: string): Promise<StarterPromptDto> => {
      if (!tauriAvailable) {
        const task = snapshotRef.current?.tasks.find(
          (t) => t.task_id === taskId,
        );
        return {
          task_id: taskId,
          title: task?.title ?? taskId,
          wave: task?.wave ?? 1,
          execution_mode: "parallel",
          can_start_now: task?.status === "ready",
          depends_on: task?.depends_on ?? [],
          prompt_text: `Claim and implement ${taskId} using gary-worker MCP workflow.`,
        };
      }
      return runIpc(() =>
        invoke<StarterPromptDto>("get_starter_prompt", { task_id: taskId }),
      );
    },
    [tauriAvailable, runIpc],
  );

  const approveTakeover = useCallback(
    async (requestId: number): Promise<TakeoverRequestDto> => {
      if (!tauriAvailable) {
        const cur = snapshotRef.current?.pending_takeover;
        const decided: TakeoverRequestDto = {
          request_id: requestId,
          challenger_session_id: cur?.challenger_session_id ?? "challenger",
          challenger_client: cur?.challenger_client ?? "Client",
          challenger_model: cur?.challenger_model ?? "model",
          current_session_id: cur?.current_session_id ?? "current",
          current_client: cur?.current_client ?? "Client",
          current_model: cur?.current_model ?? null,
          reason: cur?.reason ?? "",
          status: "approved",
          created_at: cur?.created_at ?? Date.now(),
          decided_at: Date.now(),
        };
        updateMockSnapshot((prev) => ({ ...prev, pending_takeover: null }));
        return decided;
      }
      return runIpc(async () => {
        const decided = await invoke<TakeoverRequestDto>("approve_takeover", {
          request_id: requestId,
        });
        setSnapshot((prev) =>
          prev ? { ...prev, pending_takeover: null } : prev,
        );
        return decided;
      });
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const denyTakeover = useCallback(
    async (requestId: number): Promise<TakeoverRequestDto> => {
      if (!tauriAvailable) {
        const cur = snapshotRef.current?.pending_takeover;
        const decided: TakeoverRequestDto = {
          request_id: requestId,
          challenger_session_id: cur?.challenger_session_id ?? "challenger",
          challenger_client: cur?.challenger_client ?? "Client",
          challenger_model: cur?.challenger_model ?? "model",
          current_session_id: cur?.current_session_id ?? "current",
          current_client: cur?.current_client ?? "Client",
          current_model: cur?.current_model ?? null,
          reason: cur?.reason ?? "",
          status: "denied",
          created_at: cur?.created_at ?? Date.now(),
          decided_at: Date.now(),
        };
        updateMockSnapshot((prev) => ({ ...prev, pending_takeover: null }));
        return decided;
      }
      return runIpc(async () => {
        const decided = await invoke<TakeoverRequestDto>("deny_takeover", {
          request_id: requestId,
        });
        setSnapshot((prev) =>
          prev ? { ...prev, pending_takeover: null } : prev,
        );
        return decided;
      });
    },
    [tauriAvailable, runIpc, updateMockSnapshot],
  );

  const checkForUpdates = useCallback(
    async (options?: { silent?: boolean }): Promise<UpdateCheckDto | null> => {
      const silent = options?.silent ?? false;
      if (!tauriAvailable) {
        const mock: UpdateCheckDto = {
          current_version: "3.0.0",
          latest_version: "3.0.0",
          latest_tag: "v3.0.0",
          update_available: false,
          release_url: "https://github.com/jasyohuang/gary/releases",
          release_notes: "Running in browser preview mode.",
          published_at: null,
          cli_asset_name: null,
          desktop_asset_name: null,
          desktop_download_url: null,
          auto_update_available: false,
          auto_update_reason: null,
        };
        setUpdateInfo(mock);
        return mock;
      }

      setCheckingUpdate(true);
      try {
        const info = await invoke<UpdateCheckDto>("check_for_updates");
        setUpdateInfo(info);
        return info;
      } catch (err) {
        if (silent) {
          return null;
        }
        throw err instanceof Error ? err : new Error(String(err));
      } finally {
        setCheckingUpdate(false);
      }
    },
    [tauriAvailable],
  );

  const openExternalUrl = useCallback(
    async (url: string): Promise<void> => {
      if (!tauriAvailable) {
        if (typeof window !== "undefined") {
          window.open(url, "_blank", "noopener,noreferrer");
        }
        return;
      }
      await runIpc(() => invoke<void>("open_external_url", { url }));
    },
    [tauriAvailable, runIpc],
  );

  const updateGaryCli = useCallback(async (): Promise<CliUpdateResultDto> => {
    if (!tauriAvailable) {
      return {
        previous_version: "3.0.0",
        new_version: "3.0.0",
        installed_path: "~/.local/bin/gary",
        sha256_verified: true,
        already_up_to_date: true,
        skills_refreshed: false,
        note: "CLI self-update runs in the desktop Tauri runtime or via `gary update`.",
      };
    }

    setUpdatingCli(true);
    try {
      return await invoke<CliUpdateResultDto>("update_gary_cli");
    } catch (err) {
      throw err instanceof Error ? err : new Error(String(err));
    } finally {
      setUpdatingCli(false);
    }
  }, [tauriAvailable]);

  const installDesktopUpdate = useCallback(
    async (includeCli = true): Promise<void> => {
      if (!tauriAvailable) {
        throw new Error(
          "One-click desktop auto-update runs inside the native G.A.R.Y. Desktop App.",
        );
      }
      setInstallingUpdate(true);
      setUpdateProgress({
        stage: "checking",
        message: "Verifying signed update manifest…",
        downloaded_bytes: 0,
        total_bytes: null,
        percent: null,
      });
      try {
        await invoke<void>("install_desktop_update", {
          include_cli: includeCli,
        });
      } catch (err) {
        setInstallingUpdate(false);
        setUpdateProgress(null);
        throw err instanceof Error ? err : new Error(String(err));
      }
    },
    [tauriAvailable],
  );

  useEffect(() => {
    if (!tauriAvailable) return;
    void checkForUpdates({ silent: true });
  }, [tauriAvailable, checkForUpdates]);

  return {
    snapshot,
    loading,
    error,
    isTauri: tauriAvailable,
    clearError,
    refreshSnapshot,
    listProjects,
    selectProject,
    initProject,
    pickFolder,
    getGraphSlice,
    getTaskDiff,
    getProjectMap,
    approveTask,
    rejectTask,
    rethinkTask,
    toggleHumanLock,
    releaseLocks,
    reindexGraph,
    checkSecurity,
    updateFlawList,
    ignoreFinding,
    unignoreFinding,
    updateWorkflowConfig,
    getStarterPrompt,
    approveTakeover,
    denyTakeover,
    updateInfo,
    checkingUpdate,
    updatingCli,
    installingUpdate,
    updateProgress,
    checkForUpdates,
    openExternalUrl,
    updateGaryCli,
    installDesktopUpdate,
  };
}
