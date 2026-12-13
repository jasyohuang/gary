import { useState } from "react";
import type { DesktopSnapshot } from "../types/gary";
import { ProjectSwitcher } from "./ProjectSwitcher";

export interface HeaderProps {
  snapshot: DesktopSnapshot;
  theme: "dark" | "light";
  onToggleTheme: () => void;
  onSelectProject: (repoPath: string) => void | Promise<void>;
  onReindexGraph: () => void | Promise<void>;
  onOpenSettings: () => void;
  onOpenRadar?: () => void;
  reindexing?: boolean;
}

export function Header({
  snapshot,
  theme,
  onToggleTheme,
  onSelectProject,
  onReindexGraph,
  onOpenSettings,
  onOpenRadar,
  reindexing,
}: HeaderProps) {
  const [internalReindexing, setInternalReindexing] = useState(false);
  const isReindexing = reindexing ?? internalReindexing;

  const collisionCount = snapshot.collisions.length;
  const hasRedCollision = snapshot.collisions.some((c) => c.severity === "red");
  const collisionTone =
    collisionCount === 0 ? "clear" : hasRedCollision ? "red" : "amber";

  async function handleReindex() {
    if (isReindexing) return;
    try {
      setInternalReindexing(true);
      await onReindexGraph();
    } finally {
      setInternalReindexing(false);
    }
  }

  return (
    <header className="gary-header">
      <div className="gary-header-left">
        <ProjectSwitcher
          projects={snapshot.projects}
          activeRepoRoot={snapshot.repo_root}
          activeProjectName={snapshot.project_name}
          activeStoreMode={snapshot.store_mode}
          onSelectProject={onSelectProject}
        />

        <span
          className={`gary-mode-badge gary-mode-badge--${snapshot.store_mode}`}
          title={`Store mode: ${snapshot.store_mode}`}
        >
          {snapshot.store_mode}
        </span>

        <span className="gary-repo-hash" title={`Repository hash: ${snapshot.repo_hash}`}>
          #{snapshot.repo_hash.slice(0, 8)}
        </span>
      </div>

      <div className="gary-header-right">
        {onOpenRadar ? (
          <button
            type="button"
            className={`gary-collision-pill gary-collision-pill--${collisionTone}`}
            onClick={onOpenRadar}
            aria-label={`${collisionCount} active file collisions. Open Radar view.`}
          >
            <span className="gary-collision-dot" aria-hidden="true" />
            <span>
              {collisionCount === 0
                ? "0 collisions"
                : `${collisionCount} collision${collisionCount === 1 ? "" : "s"}`}
            </span>
          </button>
        ) : (
          <span
            className={`gary-collision-pill gary-collision-pill--${collisionTone}`}
          >
            <span className="gary-collision-dot" aria-hidden="true" />
            <span>
              {collisionCount === 0
                ? "0 collisions"
                : `${collisionCount} collision${collisionCount === 1 ? "" : "s"}`}
            </span>
          </span>
        )}

        <button
          type="button"
          className="gary-btn gary-btn--secondary"
          aria-busy={isReindexing}
          disabled={isReindexing}
          onClick={() => void handleReindex()}
        >
          <span className={isReindexing ? "gary-spin" : ""} aria-hidden="true">
            ↻
          </span>
          <span>{isReindexing ? "Indexing…" : "Re-index Graph"}</span>
        </button>

        <button
          type="button"
          className="gary-btn gary-btn--ghost"
          aria-pressed={theme === "dark"}
          aria-label={`Switch to ${theme === "dark" ? "light" : "dark"} theme`}
          onClick={onToggleTheme}
        >
          <span aria-hidden="true">{theme === "dark" ? "☀️" : "🌙"}</span>
          <span>{theme === "dark" ? "Light" : "Dark"}</span>
        </button>

        <button
          type="button"
          className="gary-btn gary-btn--secondary"
          aria-label="Open workflow settings"
          onClick={onOpenSettings}
        >
          <span aria-hidden="true">⚙</span>
          <span>Settings</span>
        </button>
      </div>
    </header>
  );
}
