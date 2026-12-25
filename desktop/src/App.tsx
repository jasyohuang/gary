import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import "./index.css";
import { BoardView } from "./components/BoardView";
import { GateView } from "./components/GateView";
import { Header } from "./components/Header";
import { AlertIcon, CheckIcon, CloseIcon, FolderPlusIcon } from "./components/Icons";
import { MapView } from "./components/MapView";
import { PlanView } from "./components/PlanView";
import { PulseView } from "./components/PulseView";
import { RadarView } from "./components/RadarView";
import { SettingsModal } from "./components/SettingsModal";
import { Sidebar, type DesktopTab } from "./components/Sidebar";
import { TakeoverModal } from "./components/TakeoverModal";
import { UpdateModal } from "./components/UpdateModal";
import { UpdatePill } from "./components/UpdatePill";
import { useGary } from "./hooks/useGary";
import type { DesktopSnapshot, StoreMode } from "./types/gary";

type ThemeMode = "dark" | "light";

const THEME_STORAGE_KEY = "gary-desktop-theme";

interface CommandItem {
  id: string;
  category: "Navigation" | "Gary" | "Workspace" | "Projects";
  title: string;
  subtitle: string;
  shortcut?: string;
  keywords: string;
  perform: () => void | Promise<void>;
}

function readInitialTheme(): ThemeMode {
  if (typeof window === "undefined") return "dark";
  try {
    const saved = window.localStorage.getItem(THEME_STORAGE_KEY);
    if (saved === "light" || saved === "dark") {
      return saved;
    }
  } catch {
    // Ignore storage access errors in restricted webviews.
  }
  return "dark";
}

function isEditableElement(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  if (tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT") {
    return true;
  }
  return target.isContentEditable;
}

function detectIsMac(): boolean {
  if (typeof navigator === "undefined") return false;
  const nav = navigator as Navigator & {
    userAgentData?: { platform?: string };
  };
  const platform = nav.userAgentData?.platform ?? navigator.platform ?? "";
  return (
    /mac|iphone|ipad|ipod/i.test(platform) ||
    /mac os x/i.test(navigator.userAgent ?? "")
  );
}

function formatRelativeSync(timestampMs: number, referenceMs: number): string {
  if (!timestampMs) return "just now";
  const normalized = timestampMs < 1e12 ? timestampMs * 1000 : timestampMs;
  const diffSec = Math.max(0, Math.floor((referenceMs - normalized) / 1000));
  if (diffSec < 5) return "just now";
  if (diffSec < 60) return `${diffSec}s ago`;
  const diffMin = Math.floor(diffSec / 60);
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHr = Math.floor(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h ago`;
  return `${Math.floor(diffHr / 24)}d ago`;
}

async function copyPromptToClipboard(text: string): Promise<boolean> {
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fallback below
    }
  }
  if (typeof document !== "undefined") {
    try {
      const textarea = document.createElement("textarea");
      textarea.value = text;
      textarea.setAttribute("readonly", "true");
      textarea.style.position = "fixed";
      textarea.style.opacity = "0";
      document.body.appendChild(textarea);
      textarea.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(textarea);
      return ok;
    } catch {
      return false;
    }
  }
  return false;
}

function buildBrainstormPrompt(snapshot: DesktopSnapshot): string {
  return [
    `Follow the \`gary-brainstorm\` skill for repository \`${snapshot.repo_root}\` (${snapshot.project_name}).`,
    "",
    "Interview me on goals, architecture, constraints, and verification criteria, then write a structured `docs/BLUEPRINT.md` ready for Mastermind task decomposition.",
  ].join("\n");
}

function buildMastermindTakeoverPrompt(snapshot: DesktopSnapshot): string {
  const bpClause = snapshot.blueprint_path
    ? ` Read \`${snapshot.blueprint_path}\` if needed, then`
    : " Then";
  return [
    `Follow the \`gary-mastermind\` skill strictly for repository \`${snapshot.repo_root}\`.`,
    "",
    `1. Call \`register_session(role="mastermind", model="<your-model>", force_takeover=true, reason="User-requested Mastermind takeover", repo_path="${snapshot.repo_root}")\` and save \`session_id\`.`,
    `2. Wait for human approval if a takeover prompt appears in the G.A.R.Y. cockpit.${bpClause} call \`sync_state(session_id="<session_id>")\` to review \`mastermind_doc\`, \`mastermind_log\`, active tasks, and locks before continuing coordination.`,
  ].join("\n");
}

function fuzzyMatchScore(query: string, candidate: string): number {
  const q = query.trim().toLowerCase();
  if (!q) return 1;
  const text = candidate.toLowerCase();
  const directIdx = text.indexOf(q);
  if (directIdx !== -1) {
    return 1000 - directIdx * 2 - text.length * 0.05;
  }
  let qi = 0;
  let score = 0;
  let consecutive = 0;
  for (let i = 0; i < text.length && qi < q.length; i++) {
    if (text[i] === q[qi]) {
      qi++;
      consecutive++;
      score += 10 + consecutive * 6;
    } else {
      consecutive = 0;
    }
  }
  return qi === q.length ? score : -1;
}

export function App() {
  const {
    snapshot,
    loading,
    error,
    isTauri,
    clearError,
    refreshSnapshot,
    selectProject,
    initProject,
    getGraphSlice,
    getTaskDiff,
    getProjectMap,
    approveTask,
    rejectTask,
    rethinkTask,
    toggleHumanLock,
    reindexGraph,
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
  } = useGary();

  const [theme, setTheme] = useState<ThemeMode>(readInitialTheme);
  const [activeTab, setActiveTab] = useState<DesktopTab>("pulse");
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [updateModalOpen, setUpdateModalOpen] = useState(false);
  const [updateInitialError, setUpdateInitialError] = useState<string | null>(null);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [commandQuery, setCommandQuery] = useState("");
  const [commandActiveIndex, setCommandActiveIndex] = useState(0);
  const [toastMessage, setToastMessage] = useState<string | null>(null);
  const [focusedTaskId, setFocusedTaskId] = useState<string | null>(null);
  const [focusedFilePath, setFocusedFilePath] = useState<string | null>(null);
  const [takeoverBusy, setTakeoverBusy] = useState<"approve" | "deny" | null>(null);
  const [dismissedTakeoverId, setDismissedTakeoverId] = useState<number | null>(null);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

  // Empty boot screen inline "Open / Initialize Repo…" form state
  const [bootRepoPath, setBootRepoPath] = useState("");
  const [bootStoreMode, setBootStoreMode] = useState<StoreMode>("global");
  const [bootInitBusy, setBootInitBusy] = useState(false);
  const [bootInitError, setBootInitError] = useState<string | null>(null);

  const commandInputRef = useRef<HTMLInputElement | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  const isMac = useMemo(() => detectIsMac(), []);
  const paletteShortcut = isMac ? "⌘K" : "Ctrl+K";

  const dismissToast = useCallback(() => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
      toastTimerRef.current = null;
    }
    setToastMessage(null);
  }, []);

  const notify = useCallback((message: string) => {
    if (toastTimerRef.current !== null) {
      window.clearTimeout(toastTimerRef.current);
    }
    setToastMessage(message);
    toastTimerRef.current = window.setTimeout(() => {
      setToastMessage(null);
      toastTimerRef.current = null;
    }, 3000);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimerRef.current !== null) {
        window.clearTimeout(toastTimerRef.current);
      }
    };
  }, []);

  useEffect(() => {
    const timer = window.setInterval(() => {
      setNowMs(Date.now());
    }, 10_000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    if (snapshot?.generated_at) {
      setNowMs(Date.now());
    }
  }, [snapshot?.generated_at]);

  useEffect(() => {
    if (!snapshot?.pending_takeover && dismissedTakeoverId !== null) {
      setDismissedTakeoverId(null);
    }
  }, [snapshot?.pending_takeover, dismissedTakeoverId]);

  const takeoverModalOpen = Boolean(
    snapshot?.pending_takeover &&
      snapshot.pending_takeover.request_id !== dismissedTakeoverId &&
      !commandPaletteOpen &&
      !settingsOpen &&
      !updateModalOpen,
  );

  const clearFocusedTask = useCallback(() => {
    setFocusedTaskId(null);
  }, []);

  const clearFocusedFile = useCallback(() => {
    setFocusedFilePath(null);
  }, []);

  const handleInspectTask = useCallback(
    (taskId: string, preferredTab?: "board" | "gate") => {
      setFocusedTaskId(taskId);
      if (preferredTab) {
        setActiveTab(preferredTab);
        return;
      }
      const matched = snapshot?.tasks.find((t) => t.task_id === taskId);
      setActiveTab(matched?.status === "review" ? "gate" : "board");
    },
    [snapshot?.tasks],
  );

  const handleInspectFile = useCallback((filePath: string) => {
    setFocusedFilePath(filePath);
    setActiveTab("radar");
  }, []);

  const handleTakeoverAction = useCallback(
    async (action: "approve" | "deny", requestId: number) => {
      if (takeoverBusy !== null) return;
      try {
        setTakeoverBusy(action);
        if (action === "approve") {
          await approveTakeover(requestId);
          notify(`Approved Mastermind takeover #${requestId}`);
        } else {
          await denyTakeover(requestId);
          notify(`Denied Mastermind takeover #${requestId}`);
        }
      } finally {
        setTakeoverBusy(null);
      }
    },
    [takeoverBusy, approveTakeover, denyTakeover, notify],
  );

  async function handleBootInitSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (bootInitBusy) return;
    const trimmedPath = bootRepoPath.trim();
    if (!trimmedPath) {
      setBootInitError("Enter an absolute path to a Git repository.");
      return;
    }
    try {
      setBootInitBusy(true);
      setBootInitError(null);
      await initProject(trimmedPath, bootStoreMode);
      setBootRepoPath("");
      notify(`Opened ${trimmedPath}`);
    } catch (err) {
      setBootInitError(err instanceof Error ? err.message : String(err));
    } finally {
      setBootInitBusy(false);
    }
  }

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    try {
      window.localStorage.setItem(THEME_STORAGE_KEY, theme);
    } catch {
      // Ignore storage persistence errors.
    }
  }, [theme]);

  const toggleTheme = useCallback(() => {
    setTheme((prev) => (prev === "dark" ? "light" : "dark"));
  }, []);

  const openUpdateModal = useCallback(() => {
    setUpdateInitialError(null);
    setUpdateModalOpen(true);
  }, []);

  const openCommandPalette = useCallback(() => {
    setCommandQuery("");
    setCommandActiveIndex(0);
    setCommandPaletteOpen(true);
  }, []);

  const closeCommandPalette = useCallback(() => {
    setCommandPaletteOpen(false);
    setCommandQuery("");
  }, []);

  // Focus search box whenever Command Palette opens.
  useEffect(() => {
    if (!commandPaletteOpen) return;
    const frame = window.requestAnimationFrame(() => {
      commandInputRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [commandPaletteOpen]);

  // Global keyboard shortcuts: 1-6 tabs, Cmd/Ctrl+K command palette, Esc dismiss.
  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      const key = event.key;
      const lower = key.toLowerCase();

      if ((event.metaKey || event.ctrlKey) && lower === "k") {
        if (!isEditableElement(event.target) || commandPaletteOpen) {
          event.preventDefault();
          if (commandPaletteOpen) {
            closeCommandPalette();
          } else {
            openCommandPalette();
          }
        }
        return;
      }

      if (key === "Escape") {
        if (commandPaletteOpen) {
          event.preventDefault();
          closeCommandPalette();
          return;
        }
        if (settingsOpen) {
          event.preventDefault();
          setSettingsOpen(false);
          return;
        }
        if (updateModalOpen) {
          event.preventDefault();
          if (!installingUpdate) setUpdateModalOpen(false);
          return;
        }
        if (error && !isEditableElement(event.target)) {
          clearError();
          return;
        }
        if (toastMessage && !isEditableElement(event.target)) {
          dismissToast();
        }
        return;
      }

      if (
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        commandPaletteOpen ||
        settingsOpen ||
        updateModalOpen ||
        isEditableElement(event.target)
      ) {
        return;
      }

      if (key === "1") {
        event.preventDefault();
        setActiveTab("pulse");
      } else if (key === "2") {
        event.preventDefault();
        setActiveTab("board");
      } else if (key === "3") {
        event.preventDefault();
        setActiveTab("radar");
      } else if (key === "4") {
        event.preventDefault();
        setActiveTab("gate");
      } else if (key === "5") {
        event.preventDefault();
        setActiveTab("plan");
      } else if (key === "6") {
        event.preventDefault();
        setActiveTab("map");
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [
    commandPaletteOpen,
    settingsOpen,
    updateModalOpen,
    installingUpdate,
    error,
    toastMessage,
    clearError,
    dismissToast,
    openCommandPalette,
    closeCommandPalette,
  ]);

  const commands = useMemo<CommandItem[]>(() => {
    const items: CommandItem[] = [
      {
        id: "nav-pulse",
        category: "Navigation",
        title: "Go to Pulse",
        subtitle: "Watchtower sessions, Skills & Mastermind Continuity",
        shortcut: "1",
        keywords: "pulse watchtower sessions skills mastermind continuity",
        perform: () => setActiveTab("pulse"),
      },
      {
        id: "nav-board",
        category: "Navigation",
        title: "Go to Board",
        subtitle: "Kanban columns, Wave DAG & task inspector",
        shortcut: "2",
        keywords: "board kanban waves dag tasks starter prompt",
        perform: () => setActiveTab("board"),
      },
      {
        id: "nav-radar",
        category: "Navigation",
        title: "Go to Radar",
        subtitle: "CodeGraph explorer, collisions & human locks",
        shortcut: "3",
        keywords: "radar codegraph locks collisions explorer",
        perform: () => setActiveTab("radar"),
      },
      {
        id: "nav-gate",
        category: "Navigation",
        title: "Go to Gate",
        subtitle: "Review worker diffs, approve, reject or rethink",
        shortcut: "4",
        keywords: "gate diff merge review approve reject rethink",
        perform: () => setActiveTab("gate"),
      },
      {
        id: "nav-plan",
        category: "Navigation",
        title: "Go to Plan",
        subtitle: "Development roadmap, progress & assigned workers",
        shortcut: "5",
        keywords: "plan roadmap progress build workers milestones",
        perform: () => setActiveTab("plan"),
      },
      {
        id: "nav-map",
        category: "Navigation",
        title: "Go to Map",
        subtitle: "Blueprint, features and design in pictures and plain words",
        shortcut: "6",
        keywords: "map grand blueprint features design overview picture",
        perform: () => setActiveTab("map"),
      },
      {
        id: "workspace-theme",
        category: "Workspace",
        title: `Switch to ${theme === "dark" ? "Light" : "Dark"} Theme`,
        subtitle: `Currently using ${theme} cockpit palette`,
        keywords: "theme dark light appearance colors",
        perform: () => {
          const next = theme === "dark" ? "light" : "dark";
          toggleTheme();
          notify(`Switched to ${next} theme`);
        },
      },
      {
        id: "workspace-reindex",
        category: "Workspace",
        title: "Re-index CodeGraph",
        subtitle: "Rebuild symbol call graph and collision radar",
        keywords: "reindex codegraph graph refresh symbols",
        perform: async () => {
          await reindexGraph();
          notify("CodeGraph re-indexed");
        },
      },
      {
        id: "workspace-refresh",
        category: "Workspace",
        title: "Refresh Snapshot",
        subtitle: "Reload tasks, sessions, locks & continuity telemetry",
        keywords: "refresh reload snapshot sync state",
        perform: async () => {
          await refreshSnapshot();
          notify("Snapshot refreshed");
        },
      },
      {
        id: "workspace-settings",
        category: "Workspace",
        title: "Open Workflow Settings",
        subtitle: "Configure review mode, merge policy & worker parallelism",
        keywords: "settings workflow config preferences policy",
        perform: () => setSettingsOpen(true),
      },
      {
        id: "gary-check-updates",
        category: "Gary",
        title: "Check for Updates",
        subtitle: "Check GitHub Releases for newer G.A.R.Y. CLI & Desktop versions",
        keywords: "update upgrade release version github download cli",
        perform: async () => {
          setUpdateInitialError(null);
          try {
            const info = await checkForUpdates({ silent: false });
            if (info?.update_available) {
              setUpdateModalOpen(true);
            } else if (info) {
              notify(`G.A.R.Y. v${info.current_version} is up to date`);
            }
          } catch (err) {
            const msg = err instanceof Error ? err.message : String(err);
            setUpdateInitialError(msg);
            setUpdateModalOpen(true);
          }
        },
      },
    ];

    if (snapshot) {
      items.push(
        {
          id: "workspace-copy-brainstorm",
          category: "Workspace",
          title: "Copy Brainstorm Prompt (gary-brainstorm)",
          subtitle: `Copy repo-scoped brainstorm prompt for ${snapshot.project_name}`,
          keywords: "copy brainstorm prompt gary-brainstorm blueprint",
          perform: async () => {
            const ok = await copyPromptToClipboard(buildBrainstormPrompt(snapshot));
            notify(
              ok
                ? "Copied gary-brainstorm prompt"
                : "Could not access clipboard",
            );
          },
        },
        {
          id: "workspace-copy-takeover",
          category: "Workspace",
          title: "Copy Mastermind Takeover Prompt",
          subtitle: `Copy force_takeover prompt for ${snapshot.repo_root}`,
          keywords: "copy mastermind takeover prompt force_takeover handoff",
          perform: async () => {
            const ok = await copyPromptToClipboard(
              buildMastermindTakeoverPrompt(snapshot),
            );
            notify(
              ok
                ? "Copied Mastermind takeover prompt"
                : "Could not access clipboard",
            );
          },
        },
      );

      if (snapshot.blueprint_path) {
        items.push({
          id: "workspace-blueprint",
          category: "Workspace",
          title: "Open / View Project Blueprint",
          subtitle: `View ${snapshot.blueprint_path} in Map tab`,
          keywords: "open view project blueprint docs architecture plan",
          perform: () => {
            setActiveTab("map");
            notify(`Opened Blueprint (${snapshot.blueprint_path})`);
          },
        });
      }

      if (snapshot.pending_takeover) {
        const takeover = snapshot.pending_takeover;
        items.push(
          {
            id: "workspace-approve-takeover",
            category: "Workspace",
            title: "Approve Pending Mastermind Takeover",
            subtitle: `Approve #${takeover.request_id} (${takeover.challenger_client} · ${takeover.challenger_model})`,
            keywords: "approve pending mastermind takeover lease",
            perform: async () => {
              await handleTakeoverAction("approve", takeover.request_id);
            },
          },
          {
            id: "workspace-deny-takeover",
            category: "Workspace",
            title: "Deny Pending Mastermind Takeover",
            subtitle: `Deny #${takeover.request_id} from ${takeover.challenger_model}`,
            keywords: "deny reject pending mastermind takeover lease",
            perform: async () => {
              await handleTakeoverAction("deny", takeover.request_id);
            },
          },
        );
      }

      for (const project of snapshot.projects) {
        const isCurrent =
          project.is_active || project.path === snapshot.repo_root;
        items.push({
          id: `project-${project.repo_hash}-${project.path}`,
          category: "Projects",
          title: `Switch Project: ${project.name}`,
          subtitle: isCurrent
            ? `${project.path} (active · ${project.mode})`
            : `${project.path} (${project.mode})`,
          keywords: `project switch repo ${project.name} ${project.path} ${project.mode}`,
          perform: async () => {
            await selectProject(project.path);
            notify(`Switched project to ${project.name}`);
          },
        });
      }
    }

    return items;
  }, [
    theme,
    snapshot,
    toggleTheme,
    reindexGraph,
    refreshSnapshot,
    selectProject,
    notify,
    handleTakeoverAction,
    checkForUpdates,
  ]);

  const filteredCommands = useMemo(() => {
    const q = commandQuery.trim();
    if (!q) return commands;
    return commands
      .map((item) => ({
        item,
        score: fuzzyMatchScore(
          q,
          `${item.title} ${item.subtitle} ${item.category} ${item.keywords}`,
        ),
      }))
      .filter((entry) => entry.score >= 0)
      .sort((a, b) => b.score - a.score)
      .map((entry) => entry.item);
  }, [commands, commandQuery]);

  useEffect(() => {
    setCommandActiveIndex((prev) => {
      if (filteredCommands.length === 0) return 0;
      return Math.min(prev, filteredCommands.length - 1);
    });
  }, [filteredCommands]);

  const executeCommand = useCallback(
    async (item: CommandItem) => {
      closeCommandPalette();
      try {
        await item.perform();
      } catch {
        // IPC errors are surfaced via useGary().error banner.
      }
    },
    [closeCommandPalette],
  );

  const handlePaletteKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (filteredCommands.length > 0) {
        setCommandActiveIndex((prev) => (prev + 1) % filteredCommands.length);
      }
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (filteredCommands.length > 0) {
        setCommandActiveIndex(
          (prev) => (prev - 1 + filteredCommands.length) % filteredCommands.length,
        );
      }
    } else if (event.key === "Enter") {
      event.preventDefault();
      const target = filteredCommands[commandActiveIndex];
      if (target) {
        void executeCommand(target);
      }
    } else if (event.key === "Escape") {
      event.preventDefault();
      closeCommandPalette();
    }
  };

  return (
    <div className="gary-app" data-theme={theme}>
      {error ? (
        <div className="gary-error-toast" role="alert" aria-live="assertive">
          <div className="gary-error-toast__body">
            <span className="gary-error-toast__badge">IPC Error</span>
            <span className="gary-error-toast__msg">{error}</span>
          </div>
          <div className="gary-error-toast__actions">
            <button
              type="button"
              className="gary-btn gary-btn--xs gary-btn--ghost"
              onClick={() => void refreshSnapshot()}
            >
              Retry
            </button>
            <button
              type="button"
              className="gary-btn gary-btn--xs gary-btn--ghost"
              aria-label="Dismiss error banner"
              onClick={clearError}
            >
              Dismiss (Esc)
            </button>
          </div>
        </div>
      ) : null}

      {!snapshot ? (
        <main className="gary-boot-screen" aria-live="polite">
          <div className="gary-boot-card">
            <span className="gary-boot-snail" aria-hidden="true">
              🐌
            </span>
            <h1 className="gary-boot-title">G.A.R.Y. Agent Cockpit</h1>
            <p className="gary-boot-subtitle">
              {loading
                ? "Connecting to workspace telemetry and CodeGraph…"
                : "No workspace snapshot loaded yet."}
            </p>
            <UpdatePill updateInfo={updateInfo} onOpenUpdate={openUpdateModal} />
            {!loading ? (
              <div className="gary-boot-actions">
                <button
                  type="button"
                  className="gary-btn gary-btn--primary"
                  onClick={() => void refreshSnapshot()}
                >
                  Retry Connection
                </button>

                <form
                  className="gary-init-repo-form"
                  onSubmit={(e) => void handleBootInitSubmit(e)}
                >
                  <div className="gary-init-repo-form__header">
                    <FolderPlusIcon size={15} />
                    <span>Open / Initialize Repo…</span>
                  </div>
                  <input
                    type="text"
                    className="gary-input"
                    placeholder="/abs/path/to/git/repo"
                    aria-label="Repository path"
                    value={bootRepoPath}
                    disabled={bootInitBusy}
                    onChange={(e) => {
                      setBootRepoPath(e.target.value);
                      if (bootInitError) setBootInitError(null);
                    }}
                  />
                  <div className="gary-init-repo-form__row">
                    <div
                      className="gary-segmented-control"
                      role="group"
                      aria-label="Store mode"
                    >
                      <button
                        type="button"
                        className={`gary-segmented-btn${
                          bootStoreMode === "global"
                            ? " gary-segmented-btn--active"
                            : ""
                        }`}
                        aria-pressed={bootStoreMode === "global"}
                        disabled={bootInitBusy}
                        onClick={() => setBootStoreMode("global")}
                      >
                        Global
                      </button>
                      <button
                        type="button"
                        className={`gary-segmented-btn${
                          bootStoreMode === "local"
                            ? " gary-segmented-btn--active"
                            : ""
                        }`}
                        aria-pressed={bootStoreMode === "local"}
                        disabled={bootInitBusy}
                        onClick={() => setBootStoreMode("local")}
                      >
                        Local
                      </button>
                    </div>
                    <button
                      type="submit"
                      className="gary-btn gary-btn--secondary"
                      disabled={bootInitBusy}
                    >
                      {bootInitBusy ? "Opening…" : "Initialize & Open"}
                    </button>
                  </div>
                  {bootInitError ? (
                    <div className="gary-alert gary-alert--red" role="alert">
                      {bootInitError}
                    </div>
                  ) : null}
                </form>
              </div>
            ) : null}
          </div>
        </main>
      ) : (
        <div className="gary-shell">
          <Sidebar
            activeTab={activeTab}
            onSelectTab={setActiveTab}
            snapshot={snapshot}
          />

          <div className="gary-shell-main">
            <Header
              snapshot={snapshot}
              theme={theme}
              onToggleTheme={toggleTheme}
              onSelectProject={async (repoPath) => {
                await selectProject(repoPath);
              }}
              onInitProject={initProject}
              onNotify={notify}
              onReindexGraph={async () => {
                await reindexGraph();
              }}
              onOpenSettings={() => setSettingsOpen(true)}
              onOpenRadar={() => setActiveTab("radar")}
              updateInfo={updateInfo}
              onOpenUpdate={openUpdateModal}
            />

            {snapshot.pending_takeover ? (
              <section
                className="gary-global-takeover"
                role="region"
                aria-label="Pending Mastermind takeover request"
              >
                <div className="gary-global-takeover__content">
                  <div className="gary-global-takeover__title">
                    <span className="gary-global-takeover__icon">
                      <AlertIcon />
                    </span>
                    <strong>Mastermind Takeover Requested</strong>
                    <span className="gary-pill gary-pill--warn">
                      #{snapshot.pending_takeover.request_id}
                    </span>
                  </div>
                  <p className="gary-global-takeover__desc">
                    <strong>
                      {snapshot.pending_takeover.challenger_client} (
                      {snapshot.pending_takeover.challenger_model})
                    </strong>{" "}
                    wants to take over from{" "}
                    <strong>
                      {snapshot.pending_takeover.current_client} (
                      {snapshot.pending_takeover.current_model ?? "unknown"})
                    </strong>
                    {snapshot.pending_takeover.reason
                      ? ` — Reason: ${snapshot.pending_takeover.reason}`
                      : "."}
                  </p>
                </div>

                <div className="gary-global-takeover__actions">
                  <button
                    type="button"
                    className="gary-btn gary-btn--xs gary-btn--secondary"
                    disabled={takeoverBusy !== null}
                    onClick={() => setDismissedTakeoverId(null)}
                  >
                    Review Popup
                  </button>
                  <button
                    type="button"
                    className="gary-btn gary-btn--xs gary-btn--primary"
                    disabled={takeoverBusy !== null}
                    onClick={() =>
                      void handleTakeoverAction(
                        "approve",
                        snapshot.pending_takeover!.request_id,
                      )
                    }
                  >
                    <CheckIcon size={14} />
                    <span>
                      {takeoverBusy === "approve"
                        ? "Approving…"
                        : "Approve Takeover"}
                    </span>
                  </button>
                  <button
                    type="button"
                    className="gary-btn gary-btn--xs gary-btn--danger"
                    disabled={takeoverBusy !== null}
                    onClick={() =>
                      void handleTakeoverAction(
                        "deny",
                        snapshot.pending_takeover!.request_id,
                      )
                    }
                  >
                    <CloseIcon size={14} />
                    <span>{takeoverBusy === "deny" ? "Denying…" : "Deny"}</span>
                  </button>
                </div>
              </section>
            ) : null}

            <main className="gary-main-content" aria-label="Workspace view">
              {activeTab === "pulse" ? (
                <PulseView
                  snapshot={snapshot}
                  onApproveTakeover={approveTakeover}
                  onDenyTakeover={denyTakeover}
                  onNavigateTab={setActiveTab}
                  hideInlineTakeoverBanner
                  onInspectTask={handleInspectTask}
                  onInspectFile={handleInspectFile}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "board" ? (
                <BoardView
                  snapshot={snapshot}
                  onFetchStarterPrompt={getStarterPrompt}
                  onRethinkTask={async (taskId, note) => {
                    await rethinkTask(taskId, note);
                  }}
                  focusedTaskId={focusedTaskId}
                  onClearFocusedTask={clearFocusedTask}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "radar" ? (
                <RadarView
                  snapshot={snapshot}
                  onFetchGraphSlice={getGraphSlice}
                  onToggleLock={async (modulePath, reason) => {
                    await toggleHumanLock(modulePath, reason);
                  }}
                  onReindex={async () => {
                    await reindexGraph();
                  }}
                  focusedFilePath={focusedFilePath}
                  onClearFocusedFile={clearFocusedFile}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "gate" ? (
                <GateView
                  snapshot={snapshot}
                  onFetchDiff={getTaskDiff}
                  onApproveTask={async (taskId, notes) => {
                    await approveTask(taskId, notes);
                  }}
                  onRejectTask={async (taskId, notes) => {
                    await rejectTask(taskId, notes);
                  }}
                  onRethinkTask={async (taskId, note) => {
                    await rethinkTask(taskId, note);
                  }}
                  focusedTaskId={focusedTaskId}
                  onClearFocusedTask={clearFocusedTask}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "plan" ? (
                <PlanView
                  snapshot={snapshot}
                  onFetchStarterPrompt={getStarterPrompt}
                  onNavigateTab={setActiveTab}
                  onInspectTask={handleInspectTask}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "map" ? (
                <MapView
                  key={snapshot.repo_root}
                  snapshot={snapshot}
                  theme={theme}
                  onFetchMap={getProjectMap}
                  onNotify={notify}
                />
              ) : null}
            </main>

            <footer className="gary-statusbar">
              <div className="gary-statusbar__left">
                {!isTauri ? (
                  <span
                    className="gary-preview-pill"
                    title={`Running outside Tauri WebView using local mock state · Synced ${new Date(
                      snapshot.generated_at,
                    ).toLocaleString()}`}
                  >
                    <span className="gary-status-dot gary-status-dot--warn" aria-hidden="true" />
                    Preview Mode (Browser Mock) · {formatRelativeSync(snapshot.generated_at, nowMs)}
                  </span>
                ) : (
                  <span
                    className="gary-live-pill"
                    title={`Snapshot synced ${formatRelativeSync(
                      snapshot.generated_at,
                      nowMs,
                    )} (${new Date(snapshot.generated_at).toLocaleString()})`}
                  >
                    <span className="gary-status-dot gary-status-dot--live" aria-hidden="true" />
                    Connected · Live · {formatRelativeSync(snapshot.generated_at, nowMs)}
                  </span>
                )}
                <span className="gary-statusbar__meta">
                  {snapshot.tasks.length} tasks · {snapshot.locks.length} locks
                </span>
              </div>

              <div className="gary-statusbar__right">
                <span className="gary-statusbar__hint">
                  <kbd className="gary-kbd">1</kbd>–<kbd className="gary-kbd">6</kbd> views
                </span>
                <button
                  type="button"
                  className="gary-btn gary-btn--xs gary-btn--ghost"
                  onClick={openCommandPalette}
                >
                  <kbd className="gary-kbd">{paletteShortcut}</kbd>
                  <span>Command Palette</span>
                </button>
              </div>
            </footer>
          </div>

          <SettingsModal
            open={settingsOpen}
            config={snapshot.workflow_config}
            onSave={async (cfg) => {
              const updated = await updateWorkflowConfig(cfg);
              notify("Workflow settings saved");
              return updated;
            }}
            onClose={() => setSettingsOpen(false)}
          />

          <TakeoverModal
            open={takeoverModalOpen}
            request={snapshot.pending_takeover}
            busy={takeoverBusy}
            onApprove={async (requestId) => {
              await handleTakeoverAction("approve", requestId);
            }}
            onDeny={async (requestId) => {
              await handleTakeoverAction("deny", requestId);
            }}
            onDefer={() => {
              if (snapshot.pending_takeover) {
                setDismissedTakeoverId(snapshot.pending_takeover.request_id);
              }
            }}
          />

          {commandPaletteOpen ? (
            <div
              className="gary-cmdk-backdrop"
              role="presentation"
              onClick={closeCommandPalette}
            >
              <div
                className="gary-cmdk-modal"
                role="dialog"
                aria-modal="true"
                aria-label="Command Palette"
                onClick={(e) => e.stopPropagation()}
                onKeyDown={handlePaletteKeyDown}
              >
                <div className="gary-cmdk-input-row">
                  <span className="gary-cmdk-icon" aria-hidden="true">
                    {isMac ? "⌘" : "Ctrl"}
                  </span>
                  <input
                    ref={commandInputRef}
                    type="text"
                    className="gary-cmdk-input"
                    placeholder="Type a command, view, Gary action, or project…"
                    value={commandQuery}
                    onChange={(e) => {
                      setCommandQuery(e.target.value);
                      setCommandActiveIndex(0);
                    }}
                    aria-label="Filter commands"
                  />
                  <kbd className="gary-kbd">Esc</kbd>
                </div>

                <div className="gary-cmdk-list" role="listbox" aria-label="Commands">
                  {filteredCommands.length === 0 ? (
                    <div className="gary-cmdk-empty">
                      No commands match “{commandQuery}”.
                    </div>
                  ) : (
                    filteredCommands.map((item, idx) => {
                      const isActive = idx === commandActiveIndex;
                      return (
                        <button
                          key={item.id}
                          type="button"
                          role="option"
                          aria-selected={isActive}
                          className={`gary-cmdk-item${
                            isActive ? " gary-cmdk-item--active" : ""
                          }`}
                          onMouseEnter={() => setCommandActiveIndex(idx)}
                          onClick={() => void executeCommand(item)}
                        >
                          <span className="gary-cmdk-item__cat">{item.category}</span>
                          <span className="gary-cmdk-item__body">
                            <span className="gary-cmdk-item__title">{item.title}</span>
                            <span className="gary-cmdk-item__sub">{item.subtitle}</span>
                          </span>
                          {item.shortcut ? (
                            <kbd className="gary-kbd">{item.shortcut}</kbd>
                          ) : null}
                        </button>
                      );
                    })
                  )}
                </div>
              </div>
            </div>
          ) : null}
        </div>
      )}

      {/* Outside the snapshot branch so updates stay reachable when loading fails.
          Stays mounted while closed, but holds release details only while open. */}
      <UpdateModal
        open={updateModalOpen}
        updateInfo={updateModalOpen ? updateInfo : null}
        checking={checkingUpdate}
        updatingCli={updatingCli}
        installingUpdate={installingUpdate}
        updateProgress={updateProgress}
        initialError={updateInitialError}
        onCheckAgain={() => checkForUpdates({ silent: false })}
        onOpenUrl={openExternalUrl}
        onUpdateCli={updateGaryCli}
        onInstallUpdate={installDesktopUpdate}
        onNotify={notify}
        onClose={() => {
          setUpdateModalOpen(false);
          setUpdateInitialError(null);
        }}
      />

      {toastMessage ? (
        <div className="gary-success-toast" role="status" aria-live="polite">
          <span className="gary-success-toast__icon" aria-hidden="true">
            <CheckIcon size={15} />
          </span>
          <span className="gary-success-toast__msg">{toastMessage}</span>
          <button
            type="button"
            className="gary-btn gary-btn--icon gary-success-toast__close"
            aria-label="Dismiss notification"
            onClick={dismissToast}
          >
            <CloseIcon size={14} />
          </button>
        </div>
      ) : null}
    </div>
  );
}

export default App;
