import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from "react";
import "./index.css";
import { BoardView } from "./components/BoardView";
import { GateView } from "./components/GateView";
import { Header } from "./components/Header";
import { PlanView } from "./components/PlanView";
import { PulseView } from "./components/PulseView";
import { RadarView } from "./components/RadarView";
import { SettingsModal } from "./components/SettingsModal";
import { Sidebar, type DesktopTab } from "./components/Sidebar";
import { useGary } from "./hooks/useGary";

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
    getGraphSlice,
    getTaskDiff,
    approveTask,
    rejectTask,
    rethinkTask,
    toggleHumanLock,
    reindexGraph,
    feedGary,
    patGary,
    cycleGaryHat,
    updateWorkflowConfig,
    getStarterPrompt,
    approveTakeover,
    denyTakeover,
  } = useGary();

  const [theme, setTheme] = useState<ThemeMode>(readInitialTheme);
  const [activeTab, setActiveTab] = useState<DesktopTab>("pulse");
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [commandPaletteOpen, setCommandPaletteOpen] = useState(false);
  const [commandQuery, setCommandQuery] = useState("");
  const [commandActiveIndex, setCommandActiveIndex] = useState(0);

  const commandInputRef = useRef<HTMLInputElement | null>(null);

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

  // Global keyboard shortcuts: 1-4 tabs, Cmd/Ctrl+K command palette, Esc dismiss.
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
        if (error && !isEditableElement(event.target)) {
          clearError();
        }
        return;
      }

      if (
        event.metaKey ||
        event.ctrlKey ||
        event.altKey ||
        commandPaletteOpen ||
        settingsOpen ||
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
      }
    }

    window.addEventListener("keydown", handleKeyDown);
    return () => window.removeEventListener("keydown", handleKeyDown);
  }, [
    commandPaletteOpen,
    settingsOpen,
    error,
    clearError,
    openCommandPalette,
    closeCommandPalette,
  ]);

  const commands = useMemo<CommandItem[]>(() => {
    const items: CommandItem[] = [
      {
        id: "nav-pulse",
        category: "Navigation",
        title: "Go to Pulse",
        subtitle: "Live ATC sessions, Gary Pet & Mastermind Continuity",
        shortcut: "1",
        keywords: "pulse atc sessions gary pet mastermind continuity",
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
        id: "workspace-theme",
        category: "Workspace",
        title: `Switch to ${theme === "dark" ? "Light" : "Dark"} Theme`,
        subtitle: `Currently using ${theme} cockpit palette`,
        keywords: "theme dark light appearance colors",
        perform: toggleTheme,
      },
      {
        id: "workspace-reindex",
        category: "Workspace",
        title: "Re-index CodeGraph",
        subtitle: "Rebuild symbol call graph and collision radar",
        keywords: "reindex codegraph graph refresh symbols",
        perform: async () => {
          await reindexGraph();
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
        id: "gary-feed",
        category: "Gary",
        title: "Feed Gary",
        subtitle: "Toss Gary a crisp leaf (+25 Fullness, +5 XP)",
        keywords: "feed gary snail pet food hunger",
        perform: async () => {
          await feedGary();
        },
      },
      {
        id: "gary-pat",
        category: "Gary",
        title: "Pat Gary",
        subtitle: "Give Gary a gentle shell pat (+15 Joy, +5 XP)",
        keywords: "pat pet gary snail happiness",
        perform: async () => {
          await patGary();
        },
      },
      {
        id: "gary-hat",
        category: "Gary",
        title: "Cycle Gary's Hat",
        subtitle: "Swap between unlocked snail hats",
        keywords: "hat cycle gary snail cosmetic",
        perform: async () => {
          await cycleGaryHat();
        },
      },
    ];

    if (snapshot) {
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
    feedGary,
    patGary,
    cycleGaryHat,
    selectProject,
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
            {!loading ? (
              <button
                type="button"
                className="gary-btn gary-btn--primary"
                onClick={() => void refreshSnapshot()}
              >
                Retry Connection
              </button>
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
              onReindexGraph={async () => {
                await reindexGraph();
              }}
              onOpenSettings={() => setSettingsOpen(true)}
              onOpenRadar={() => setActiveTab("radar")}
            />

            <main className="gary-main-content" aria-label="Workspace view">
              {activeTab === "pulse" ? (
                <PulseView
                  snapshot={snapshot}
                  onFeedGary={feedGary}
                  onPatGary={patGary}
                  onCycleGaryHat={cycleGaryHat}
                  onApproveTakeover={approveTakeover}
                  onDenyTakeover={denyTakeover}
                  onNavigateTab={setActiveTab}
                />
              ) : null}

              {activeTab === "board" ? (
                <BoardView
                  snapshot={snapshot}
                  onFetchStarterPrompt={getStarterPrompt}
                  onRethinkTask={async (taskId, note) => {
                    await rethinkTask(taskId, note);
                  }}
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
                />
              ) : null}

              {activeTab === "plan" ? (
                <PlanView
                  snapshot={snapshot}
                  onFetchStarterPrompt={getStarterPrompt}
                  onNavigateTab={setActiveTab}
                />
              ) : null}
            </main>

            <footer className="gary-statusbar">
              <div className="gary-statusbar__left">
                {!isTauri ? (
                  <span
                    className="gary-preview-pill"
                    title="Running outside Tauri WebView using local mock state"
                  >
                    <span className="gary-status-dot gary-status-dot--warn" aria-hidden="true" />
                    Preview Mode (Browser Mock)
                  </span>
                ) : (
                  <span className="gary-live-pill">
                    <span className="gary-status-dot gary-status-dot--live" aria-hidden="true" />
                    Live Tauri IPC
                  </span>
                )}
                <span className="gary-statusbar__meta">
                  {snapshot.tasks.length} tasks · {snapshot.locks.length} locks
                </span>
              </div>

              <div className="gary-statusbar__right">
                <span className="gary-statusbar__hint">
                  <kbd className="gary-kbd">1</kbd>–<kbd className="gary-kbd">5</kbd> views
                </span>
                <button
                  type="button"
                  className="gary-btn gary-btn--xs gary-btn--ghost"
                  onClick={openCommandPalette}
                >
                  <kbd className="gary-kbd">⌘K</kbd>
                  <span>Command Palette</span>
                </button>
              </div>
            </footer>
          </div>

          <SettingsModal
            open={settingsOpen}
            config={snapshot.workflow_config}
            onSave={updateWorkflowConfig}
            onClose={() => setSettingsOpen(false)}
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
                    ⌘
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
    </div>
  );
}

export default App;
