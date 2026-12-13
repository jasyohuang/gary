import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import type { ProjectEntryDto } from "../types/gary";

export interface ProjectSwitcherProps {
  projects: ProjectEntryDto[];
  activeRepoRoot: string;
  activeProjectName: string;
  activeStoreMode: string;
  onSelectProject: (repoPath: string) => void | Promise<void>;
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
  onSelectProject,
  disabled = false,
}: ProjectSwitcherProps) {
  const [open, setOpen] = useState(false);
  const [switchingPath, setSwitchingPath] = useState<string | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);
  const triggerRef = useRef<HTMLButtonElement | null>(null);
  const optionRefs = useRef<Array<HTMLButtonElement | null>>([]);
  const listboxId = useId();

  const entries: ProjectEntryDto[] =
    projects.length > 0
      ? projects
      : [
          {
            repo_hash: "active",
            path: activeRepoRoot,
            name: activeProjectName,
            mode: activeStoreMode,
            last_opened_ms: 0,
            is_active: true,
          },
        ];

  const activeEntry =
    entries.find((p) => p.is_active || p.path === activeRepoRoot) ?? entries[0];

  useEffect(() => {
    if (!open) return;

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
    if (!open) return;
    const activeIdx = Math.max(
      0,
      entries.findIndex((p) => p.is_active || p.path === activeRepoRoot),
    );
    optionRefs.current[activeIdx]?.focus();
  }, [open, activeRepoRoot, entries]);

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
        disabled={disabled || switchingPath !== null}
        onClick={() => setOpen((prev) => !prev)}
      >
        <span className="gary-project-trigger-name">
          {activeEntry?.name || activeProjectName}
        </span>
        <span
          className="gary-project-trigger-path"
          title={activeEntry?.path || activeRepoRoot}
        >
          {truncatePath(activeEntry?.path || activeRepoRoot, 34)}
        </span>
        <span className="gary-chevron" aria-hidden="true">
          {open ? "▴" : "▾"}
        </span>
      </button>

      {open ? (
        <div
          id={listboxId}
          role="listbox"
          aria-label="Registered G.A.R.Y. projects"
          className="gary-project-popover"
        >
          <div className="gary-project-popover-header">
            Switch Project ({entries.length})
          </div>
          <div className="gary-project-list">
            {entries.map((project, index) => {
              const isActive =
                project.is_active || project.path === activeRepoRoot;
              const isBusy = switchingPath === project.path;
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
                  disabled={switchingPath !== null}
                  onClick={() => void handleChoose(project)}
                  onKeyDown={(e) => handleOptionKeyDown(e, index)}
                >
                  <span className="gary-project-option-indicator" aria-hidden="true">
                    {isActive ? "●" : "○"}
                  </span>
                  <span className="gary-project-option-main">
                    <span className="gary-project-option-top">
                      <span className="gary-project-option-name">
                        {project.name}
                      </span>
                      <span
                        className={`gary-mode-badge gary-mode-badge--${project.mode}`}
                      >
                        {project.mode}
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
        </div>
      ) : null}
    </div>
  );
}
