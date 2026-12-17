import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from "react";
import type { ProjectEntryDto, StoreMode } from "../types/gary";
import { CheckIcon, ChevronIcon, CloseIcon, FolderPlusIcon } from "./Icons";

export interface ProjectSwitcherProps {
  projects: ProjectEntryDto[];
  activeRepoRoot: string;
  activeProjectName: string;
  activeStoreMode: string;
  activeRepoHash?: string;
  onSelectProject: (repoPath: string) => void | Promise<void>;
  onInitProject?: (repoPath: string, mode?: StoreMode) => Promise<unknown>;
  onNotify?: (message: string) => void;
  disabled?: boolean;
}

function truncatePath(fullPath: string, maxLength = 42): string {
  if (fullPath.length <= maxLength) return fullPath;
  const parts = fullPath.split("/").filter(Boolean);
  if (parts.length <= 2) {
    return `…${fullPath.slice(-(maxLength - 1))}`;
  }
  const tail = `/${parts.slice(-2).join("/")}`;
  if (tail.length >= maxLength - 2) {
    return `…${tail.slice(-(maxLength - 1))}`;
  }
  return `…${tail}`;
}

export function ProjectSwitcher({
  projects,
  activeRepoRoot,
  activeProjectName,
  activeStoreMode,
  activeRepoHash,
  onSelectProject,
  onInitProject,
  onNotify,
  disabled = false,
}: ProjectSwitcherProps) {
  const [open, setOpen] = useState(false);
  const [switchingPath, setSwitchingPath] = useState<string | null>(null);
  const [initOpen, setInitOpen] = useState(false);
  const [initPath, setInitPath] = useState("");
  const [initMode, setInitMode] = useState<StoreMode>("global");
  const [initBusy, setInitBusy] = useState(false);
  const [initError, setInitError] = useState<string | null>(null);

  const containerRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const initInputRef = useRef<HTMLInputElement | null>(null);
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const wasOpenRef = useRef(false);
  const listboxId = useId();

  const entries: ProjectEntryDto[] =
    projects.length > 0
      ? projects
      : [
          {
            repo_hash: activeRepoHash || "active",
            path: activeRepoRoot,
            name: activeProjectName,
            mode: activeStoreMode,
            last_opened_ms: 0,
            is_active: true,
          },
        ];

  const activeEntry =
    entries.find((p) => p.is_active || p.path === activeRepoRoot) ?? entries[0];
  const resolvedHash =
    activeEntry?.repo_hash && activeEntry.repo_hash !== "active"
      ? activeEntry.repo_hash
      : activeRepoHash ?? "";
  const resolvedPath = activeEntry?.path || activeRepoRoot;
  const triggerTooltip = resolvedHash
    ? `${resolvedPath} · #${resolvedHash.slice(0, 8)}`
    : resolvedPath;

  useEffect(() => {
    if (!open) {
      setInitOpen(false);
      setInitError(null);
      wasOpenRef.current = false;
      return;
    }

    function handlePointerDown(event: PointerEvent) {
      if (
        containerRef.current &&
        !containerRef.current.contains(event.target as Node)
      ) {
        setOpen(false);
      }
    }

    function handleKeyDown(event: globalThis.KeyboardEvent) {
      if (event.key === "Escape") {
        event.preventDefault();
        setOpen(false);
        triggerRef.current?.focus();
      }
    }

    document.addEventListener("pointerdown", handlePointerDown);
    document.addEventListener("keydown", handleKeyDown);
    return () => {
      document.removeEventListener("pointerdown", handlePointerDown);
      document.removeEventListener("keydown", handleKeyDown);
    };
  }, [open]);

  useEffect(() => {
    if (open && !wasOpenRef.current) {
      wasOpenRef.current = true;
      const activeIdx = Math.max(
        0,
        entries.findIndex((p) => p.is_active || p.path === activeRepoRoot),
      );
      optionRefs.current[activeIdx]?.focus();
    }
  }, [open, activeRepoRoot, entries]);

  useEffect(() => {
    if (open && initOpen) {
      initInputRef.current?.focus();
    }
  }, [open, initOpen]);

  async function handleChoose(project: ProjectEntryDto) {
    if (project.path === activeRepoRoot) {
      setOpen(false);
      triggerRef.current?.focus();
      return;
    }
    try {
      setSwitchingPath(project.path);
      await onSelectProject(project.path);
      setOpen(false);
      triggerRef.current?.focus();
    } finally {
      setSwitchingPath(null);
    }
  }

  async function handleInitSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (!onInitProject || initBusy) return;

    const trimmedPath = initPath.trim();
    if (!trimmedPath) {
      setInitError("Enter an absolute repository path.");
      return;
    }

    try {
      setInitBusy(true);
      setInitError(null);
      await onInitProject(trimmedPath, initMode);
      setInitPath("");
      setInitOpen(false);
      setOpen(false);
      triggerRef.current?.focus();
      onNotify?.(`Opened ${trimmedPath}`);
    } catch (err) {
      setInitError(err instanceof Error ? err.message : String(err));
    } finally {
      setInitBusy(false);
    }
  }

  function handleOptionKeyDown(
    event: KeyboardEvent<HTMLButtonElement>,
    index: number,
  ) {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      const next = (index + 1) % entries.length;
      optionRefs.current[next]?.focus();
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      const prev = (index - 1 + entries.length) % entries.length;
      optionRefs.current[prev]?.focus();
    } else if (event.key === "Home") {
      event.preventDefault();
      optionRefs.current[0]?.focus();
    } else if (event.key === "End") {
      event.preventDefault();
      optionRefs.current[entries.length - 1]?.focus();
    }
  }

  return (
    <div ref={containerRef} className="gary-project-switcher">
      <button
        ref={triggerRef}
        type="button"
        className="gary-project-trigger"
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listboxId : undefined}
        title={triggerTooltip}
        disabled={disabled || switchingPath !== null || initBusy}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span className="gary-project-trigger-name">
          {activeEntry?.name || activeProjectName}
        </span>
        <span className="gary-project-trigger-path">
          {truncatePath(resolvedPath, 34)}
        </span>
        <span
          className="gary-chevron"
          aria-hidden="true"
          style={{ display: "inline-flex", alignItems: "center" }}
        >
          <ChevronIcon size={14} direction={open ? "up" : "down"} />
        </span>
      </button>

      {open ? (
        <div className="gary-project-popover">
          <div className="gary-project-popover-header">
            Switch Project ({entries.length})
          </div>
          <div
            id={listboxId}
            role="listbox"
            aria-label="Registered G.A.R.Y. projects"
            className="gary-project-list"
          >
            {entries.map((project, index) => {
              const isActive =
                project.is_active || project.path === activeRepoRoot;
              const isBusy = switchingPath === project.path;
              const shortHash = project.repo_hash.slice(0, 8);
              return (
                <button
                  key={`${project.repo_hash}-${project.path}`}
                  ref={(el) => {
                    optionRefs.current[index] = el;
                  }}
                  type="button"
                  role="option"
                  aria-selected={isActive}
                  className={`gary-project-option ${
                    isActive ? "gary-project-option--active" : ""
                  }`}
                  disabled={switchingPath !== null || initBusy}
                  onClick={() => void handleChoose(project)}
                  onKeyDown={(e) => handleOptionKeyDown(e, index)}
                >
                  <span
                    className="gary-project-option-indicator"
                    aria-hidden="true"
                    style={{
                      display: "inline-flex",
                      width: 14,
                      justifyContent: "center",
                      flexShrink: 0,
                    }}
                  >
                    {isActive ? <CheckIcon size={13} /> : null}
                  </span>
                  <span className="gary-project-option-main">
                    <span className="gary-project-option-top">
                      <span className="gary-project-option-name">
                        {project.name}
                      </span>
                      <span
                        style={{
                          display: "inline-flex",
                          alignItems: "center",
                          gap: 6,
                          flexShrink: 0,
                        }}
                      >
                        <span
                          className="gary-repo-hash"
                          title={`Repository hash: ${project.repo_hash}`}
                        >
                          #{shortHash}
                        </span>
                        <span
                          className={`gary-mode-badge gary-mode-badge--${project.mode}`}
                        >
                          {project.mode}
                        </span>
                      </span>
                    </span>
                    <span
                      className="gary-project-option-path"
                      title={project.path}
                    >
                      {isBusy ? "Switching…" : truncatePath(project.path, 48)}
                    </span>
                  </span>
                </button>
              );
            })}
          </div>

          {onInitProject ? (
            <div
              style={{
                borderTop: "1px solid var(--gary-border)",
                padding: "8px 10px",
                background: "var(--gary-bg-elevated)",
              }}
            >
              {!initOpen ? (
                <button
                  type="button"
                  className="gary-btn gary-btn--ghost"
                  style={{ width: "100%", justifyContent: "flex-start" }}
                  onClick={() => {
                    setInitError(null);
                    setInitOpen(true);
                  }}
                >
                  <FolderPlusIcon />
                  <span>Open / Initialize Repo…</span>
                </button>
              ) : (
                <form
                  onSubmit={(e) => void handleInitSubmit(e)}
                  style={{ display: "flex", flexDirection: "column", gap: 8 }}
                >
                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: 8,
                    }}
                  >
                    <span
                      style={{
                        fontSize: 11.5,
                        fontWeight: 700,
                        color: "var(--gary-text-secondary)",
                      }}
                    >
                      Open / Initialize Repo
                    </span>
                    <button
                      type="button"
                      className="gary-btn gary-btn--icon"
                      aria-label="Cancel opening repository"
                      title="Cancel"
                      disabled={initBusy}
                      onClick={() => {
                        setInitOpen(false);
                        setInitError(null);
                      }}
                    >
                      <CloseIcon size={14} />
                    </button>
                  </div>

                  <input
                    ref={initInputRef}
                    type="text"
                    className="gary-input"
                    placeholder="/abs/path/to/git/repo"
                    aria-label="Repository path"
                    value={initPath}
                    disabled={initBusy}
                    onChange={(e) => {
                      setInitPath(e.target.value);
                      if (initError) setInitError(null);
                    }}
                  />

                  <div
                    style={{
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "space-between",
                      gap: 8,
                    }}
                  >
                    <div
                      className="gary-segmented-control"
                      role="group"
                      aria-label="Store mode"
                    >
                      <button
                        type="button"
                        className={`gary-segmented-btn ${
                          initMode === "global" ? "gary-segmented-btn--active" : ""
                        }`}
                        aria-pressed={initMode === "global"}
                        disabled={initBusy}
                        onClick={() => setInitMode("global")}
                      >
                        Global
                      </button>
                      <button
                        type="button"
                        className={`gary-segmented-btn ${
                          initMode === "local" ? "gary-segmented-btn--active" : ""
                        }`}
                        aria-pressed={initMode === "local"}
                        disabled={initBusy}
                        onClick={() => setInitMode("local")}
                      >
                        Local
                      </button>
                    </div>

                    <button
                      type="submit"
                      className="gary-btn gary-btn--primary"
                      disabled={initBusy}
                    >
                      {initBusy ? "Opening…" : "Initialize & Open"}
                    </button>
                  </div>

                  {initError ? (
                    <div
                      className="gary-alert gary-alert--red"
                      role="alert"
                      style={{ padding: "6px 8px", fontSize: 11.5 }}
                    >
                      {initError}
                    </div>
                  ) : null}
                </form>
              )}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
