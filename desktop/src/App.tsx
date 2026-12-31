import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import "./index.css";
import { FilesView } from "./components/FilesView";
import { Header } from "./components/Header";
import { HomeView } from "./components/HomeView";
import { AlertIcon, CheckIcon, CloseIcon } from "./components/Icons";
import { MapView } from "./components/MapView";
import { ReviewView } from "./components/ReviewView";
import { SecurityView } from "./components/SecurityView";
import { SettingsModal } from "./components/SettingsModal";
import { NAV_ITEMS, Sidebar, type DesktopTab } from "./components/Sidebar";
import { TakeoverModal } from "./components/TakeoverModal";
import { TasksView, type TasksMode } from "./components/TasksView";
import { UpdateModal } from "./components/UpdateModal";
import { UpdatePill } from "./components/UpdatePill";
import { WelcomeScreen } from "./components/WelcomeScreen";
import { useGary } from "./hooks/useGary";
import { copyTextToClipboard } from "./lib/clipboard";
import { buildPrompt, PROMPT_LABELS, type PromptKind } from "./lib/prompts";
import { formatRelativeTime } from "./lib/time";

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
  } = useGary();

  const [theme, setTheme] = useState<ThemeMode>(readInitialTheme);
  const [activeTab, setActiveTab] = useState<DesktopTab>("home");
  const [tasksMode, setTasksMode] = useState<TasksMode>("board");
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

  const commandInputRef = useRef<HTMLInputElement | null>(null);
  const toastTimerRef = useRef<number | null>(null);

  // The backend answers with an empty snapshot until a project has been opened.
  const project = snapshot?.repo_root ? snapshot : null;
  const onPickFolder = isTauri ? pickFolder : undefined;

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
    (taskId: string, preferredTab?: "tasks" | "review") => {
      const inReview = snapshot?.tasks.some(
        (t) => t.task_id === taskId && t.status === "review",
      );
      const tab = preferredTab ?? (inReview ? "review" : "tasks");
      if (tab === "tasks") setTasksMode("board");
      setFocusedTaskId(taskId);
      setActiveTab(tab);
    },
    [snapshot?.tasks],
  );

  const handleInspectFile = useCallback((filePath: string) => {
    setFocusedFilePath(filePath);
    setActiveTab("files");
  }, []);

  const handleTakeoverAction = useCallback(
    async (action: "approve" | "deny", requestId: number) => {
      if (takeoverBusy !== null) return;
      try {
        setTakeoverBusy(action);
        if (action === "approve") {
          await approveTakeover(requestId);
          notify("Handover approved");
        } else {
          await denyTakeover(requestId);
          notify("Handover denied");
        }
      } finally {
        setTakeoverBusy(null);
      }
    },
    [takeoverBusy, approveTakeover, denyTakeover, notify],
  );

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

  const hasProject = project !== null;

  // Focus search box whenever Command Palette opens.
  useEffect(() => {
    if (!commandPaletteOpen) return;
    const frame = window.requestAnimationFrame(() => {
      commandInputRef.current?.focus();
    });
    return () => window.cancelAnimationFrame(frame);
  }, [commandPaletteOpen]);

  // Global keyboard shortcuts: number keys for views, Cmd/Ctrl+K command palette, Esc dismiss.
  useEffect(() => {
    function handleKeyDown(event: KeyboardEvent) {
      const key = event.key;
      const lower = key.toLowerCase();

      if ((event.metaKey || event.ctrlKey) && lower === "k") {
        if (!hasProject) return;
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

      const view = NAV_ITEMS.find((item) => item.hotkey === key);
      if (view) {
        event.preventDefault();
        setActiveTab(view.id);
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [
    hasProject,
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
      ...NAV_ITEMS.map((item) => ({
        id: `nav-${item.id}`,
        category: "Navigation" as const,
        title: `Go to ${item.label}`,
        subtitle: item.description,
        shortcut: item.hotkey,
        keywords: item.keywords,
        perform: () => setActiveTab(item.id),
      })),
      {
        id: "nav-plan",
        category: "Navigation",
        title: "Go to Plan",
        subtitle: "The order of work, step by step",
        keywords: "plan roadmap progress steps waves",
        perform: () => {
          setTasksMode("plan");
          setActiveTab("tasks");
        },
      },
      {
        id: "workspace-theme",
        category: "Workspace",
        title: `Switch to ${theme === "dark" ? "Light" : "Dark"} Theme`,
        subtitle: `Currently using the ${theme} theme`,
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
        title: "Re-index code",
        subtitle: "Scan the project again so Files is up to date",
        keywords: "reindex codegraph graph refresh symbols",
        perform: async () => {
          await reindexGraph();
          notify("Code re-indexed");
        },
      },
      {
        id: "workspace-security",
        category: "Workspace",
        title: "Check for security problems",
        subtitle: "Look for leaked keys, dangerous code and risky settings",
        keywords: "security scan vulnerabilities secrets safe audit",
        perform: async () => {
          setActiveTab("security");
          await checkSecurity();
          notify("Security check finished");
        },
      },
      {
        id: "workspace-refresh",
        category: "Workspace",
        title: "Refresh",
        subtitle: "Reload tasks, agents and locks",
        keywords: "refresh reload snapshot sync state",
        perform: async () => {
          await refreshSnapshot();
          notify("Refreshed");
        },
      },
      {
        id: "workspace-settings",
        category: "Workspace",
        title: "Open Settings",
        subtitle: "Who may merge, how many agents run at once, test command",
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
      const promptItems: Array<[PromptKind, string, string]> = [
        ["brainstorm", "Copy Brainstorm Prompt", "Talk an idea through and write a blueprint"],
        ["mastermind", "Copy Planning Prompt", "Start a mastermind that plans the work"],
        ["takeover", "Copy Mastermind Takeover Prompt", "Move the mastermind role to a new session"],
      ];
      for (const [kind, title, subtitle] of promptItems) {
        items.push({
          id: `prompt-${kind}`,
          category: "Workspace",
          title,
          subtitle,
          keywords: `copy prompt gary-${kind} ${kind} handoff blueprint`,
          perform: async () => {
            const ok = await copyTextToClipboard(buildPrompt(kind, snapshot));
            notify(ok ? `Copied the ${PROMPT_LABELS[kind]}` : "Could not access the clipboard");
          },
        });
      }

      if (snapshot.pending_takeover) {
        const takeover = snapshot.pending_takeover;
        items.push(
          {
            id: "workspace-approve-takeover",
            category: "Workspace",
            title: "Approve Mastermind Handover",
            subtitle: `Approve #${takeover.request_id} (${takeover.challenger_client} · ${takeover.challenger_model})`,
            keywords: "approve pending mastermind takeover lease",
            perform: async () => {
              await handleTakeoverAction("approve", takeover.request_id);
            },
          },
          {
            id: "workspace-deny-takeover",
            category: "Workspace",
            title: "Deny Mastermind Handover",
            subtitle: `Deny #${takeover.request_id} from ${takeover.challenger_model}`,
            keywords: "deny reject pending mastermind takeover lease",
            perform: async () => {
              await handleTakeoverAction("deny", takeover.request_id);
            },
          },
        );
      }

      for (const entry of snapshot.projects) {
        const isCurrent =
          entry.is_active || entry.path === snapshot.repo_root;
        items.push({
          id: `project-${entry.repo_hash}-${entry.path}`,
          category: "Projects",
          title: `Switch Project: ${entry.name}`,
          subtitle: isCurrent
            ? `${entry.path} (active · ${entry.mode})`
            : `${entry.path} (${entry.mode})`,
          keywords: `project switch repo ${entry.name} ${entry.path} ${entry.mode}`,
          perform: async () => {
            await selectProject(entry.path);
            notify(`Switched project to ${entry.name}`);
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
    checkSecurity,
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
            <span className="gary-error-toast__badge">Error</span>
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

      {!project ? (
        loading && !snapshot ? (
          <main className="gary-boot-screen" aria-live="polite">
            <div className="gary-boot-card">
              <span className="gary-boot-snail" aria-hidden="true">
                🐌
              </span>
              <p className="gary-boot-subtitle">Loading your project…</p>
            </div>
          </main>
        ) : (
          <WelcomeScreen
            loadFailed={!snapshot}
            projects={snapshot?.projects ?? []}
            onRetry={() => void refreshSnapshot()}
            onSelectProject={selectProject}
            onInitProject={initProject}
            onPickFolder={onPickFolder}
            onNotify={notify}
            updateSlot={<UpdatePill updateInfo={updateInfo} onOpenUpdate={openUpdateModal} />}
          />
        )
      ) : (
        <div className="gary-shell">
          <Sidebar
            activeTab={activeTab}
            onSelectTab={setActiveTab}
            snapshot={project}
          />

          <div className="gary-shell-main">
            <Header
              snapshot={project}
              theme={theme}
              onToggleTheme={toggleTheme}
              onSelectProject={async (repoPath) => {
                await selectProject(repoPath);
              }}
              onInitProject={initProject}
              onPickFolder={onPickFolder}
              onNotify={notify}
              onOpenSettings={() => setSettingsOpen(true)}
              onOpenFiles={() => setActiveTab("files")}
              updateInfo={updateInfo}
              onOpenUpdate={openUpdateModal}
            />

            {project.pending_takeover ? (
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
                      #{project.pending_takeover.request_id}
                    </span>
                  </div>
                  <p className="gary-global-takeover__desc">
                    <strong>
                      {project.pending_takeover.challenger_client} (
                      {project.pending_takeover.challenger_model})
                    </strong>{" "}
                    wants to take over from{" "}
                    <strong>
                      {project.pending_takeover.current_client} (
                      {project.pending_takeover.current_model ?? "unknown"})
                    </strong>
                    {project.pending_takeover.reason
                      ? ` — Reason: ${project.pending_takeover.reason}`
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
                    Details
                  </button>
                  <button
                    type="button"
                    className="gary-btn gary-btn--xs gary-btn--primary"
                    disabled={takeoverBusy !== null}
                    onClick={() =>
                      void handleTakeoverAction(
                        "approve",
                        project.pending_takeover!.request_id,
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
                        project.pending_takeover!.request_id,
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
              {activeTab === "home" ? (
                <HomeView
                  snapshot={project}
                  onNavigateTab={setActiveTab}
                  onInspectTask={handleInspectTask}
                  onInspectFile={handleInspectFile}
                  onFetchStarterPrompt={getStarterPrompt}
                  onReviewTakeover={() => setDismissedTakeoverId(null)}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "tasks" ? (
                <TasksView
                  snapshot={project}
                  mode={tasksMode}
                  onModeChange={setTasksMode}
                  onFetchStarterPrompt={getStarterPrompt}
                  onRethinkTask={async (taskId, note) => {
                    await rethinkTask(taskId, note);
                  }}
                  onInspectTask={handleInspectTask}
                  focusedTaskId={focusedTaskId}
                  onClearFocusedTask={clearFocusedTask}
                  onOpenMap={() => setActiveTab("map")}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "files" ? (
                <FilesView
                  key={project.repo_root}
                  snapshot={project}
                  onFetchGraphSlice={getGraphSlice}
                  onLock={async (modulePath, reason) => {
                    await toggleHumanLock(modulePath, reason);
                  }}
                  onReleaseLocks={releaseLocks}
                  onReindex={async () => {
                    await reindexGraph();
                  }}
                  focusedFilePath={focusedFilePath}
                  onClearFocusedFile={clearFocusedFile}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "review" ? (
                <ReviewView
                  snapshot={project}
                  onFetchDiff={getTaskDiff}
                  onApproveTask={async (taskId, notes, acceptRisk) => {
                    await approveTask(taskId, notes, acceptRisk);
                  }}
                  onIgnoreFinding={ignoreFinding}
                  onStopIgnoring={unignoreFinding}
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

              {activeTab === "security" ? (
                <SecurityView
                  key={project.repo_root}
                  snapshot={project}
                  onCheck={async () => {
                    await checkSecurity();
                  }}
                  onUpdateList={async () => {
                    await updateFlawList();
                  }}
                  onIgnore={ignoreFinding}
                  onStopIgnoring={unignoreFinding}
                  onOpenReview={(taskId) => handleInspectTask(taskId, "review")}
                  onNotify={notify}
                />
              ) : null}

              {activeTab === "map" ? (
                <MapView
                  key={project.repo_root}
                  snapshot={project}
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
                      project.generated_at,
                    ).toLocaleString()}`}
                  >
                    <span className="gary-status-dot gary-status-dot--warn" aria-hidden="true" />
                    Preview Mode (Browser Mock) · {formatRelativeTime(project.generated_at, nowMs)}
                  </span>
                ) : (
                  <span
                    className="gary-live-pill"
                    title={`Snapshot synced ${formatRelativeTime(
                      project.generated_at,
                      nowMs,
                    )} (${new Date(project.generated_at).toLocaleString()})`}
                  >
                    <span className="gary-status-dot gary-status-dot--live" aria-hidden="true" />
                    Connected · Live · {formatRelativeTime(project.generated_at, nowMs)}
                  </span>
                )}
                <span className="gary-statusbar__meta">
                  {project.tasks.length} tasks · {project.locks.length} locks
                </span>
              </div>

              <div className="gary-statusbar__right">
                <span className="gary-statusbar__hint">
                  <kbd className="gary-kbd">1</kbd>–<kbd className="gary-kbd">{NAV_ITEMS.length}</kbd> views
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
            config={project.workflow_config}
            onSave={async (cfg) => {
              const updated = await updateWorkflowConfig(cfg);
              notify("Workflow settings saved");
              return updated;
            }}
            onClose={() => setSettingsOpen(false)}
          />

          <TakeoverModal
            open={takeoverModalOpen}
            request={project.pending_takeover}
            busy={takeoverBusy}
            onApprove={async (requestId) => {
              await handleTakeoverAction("approve", requestId);
            }}
            onDeny={async (requestId) => {
              await handleTakeoverAction("deny", requestId);
            }}
            onDefer={() => {
              if (project.pending_takeover) {
                setDismissedTakeoverId(project.pending_takeover.request_id);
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
