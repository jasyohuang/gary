import { useState } from "react";
import type { DesktopSnapshot, UpdateCheckDto } from "../types/gary";
import { DownloadIcon, MoonIcon, RefreshIcon, SettingsIcon, SunIcon } from "./Icons";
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
  onInitProject?: (repoPath: string, mode?: "global" | "local") => Promise<unknown>;
  onNotify?: (message: string) => void;
  updateInfo?: UpdateCheckDto | null;
  onOpenUpdate?: () => void;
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
  onInitProject,
  onNotify,
  updateInfo,
  onOpenUpdate,
}: HeaderProps) {
  const [internalReindexing, setInternalReindexing] = useState(false);
  const isReindexing = reindexing ?? internalReindexing;

  const collisionCount = snapshot.collisions.length;
  const hasRedCollision = snapshot.collisions.some((c) => c.severity === "red");
  const collisionTone =
    collisionCount === 0 ? "clear" : hasRedCollision ? "red" : "amber";
  const themeTooltip = `Switch to ${theme === "dark" ? "light" : "dark"} theme`;

  async function handleReindex() {
    if (isReindexing) return;
    try {
      setInternalReindexing(true);
      await onReindexGraph();
      onNotify?.("CodeGraph re-indexed");
    } finally {
      setInternalReindexing(false);
    }
  }

  return (
    <header className="gary-header">
      <div className="gary-header-left" style={{ flexWrap: "nowrap", minWidth: 0 }}>
        <ProjectSwitcher
          projects={snapshot.projects}
          activeRepoRoot={snapshot.repo_root}
          activeProjectName={snapshot.project_name}
          activeStoreMode={snapshot.store_mode}
          activeRepoHash={snapshot.repo_hash}
          onSelectProject={onSelectProject}
          onInitProject={onInitProject}
          onNotify={onNotify}
        />

        <span
          className={`gary-mode-badge gary-mode-badge--${snapshot.store_mode}`}
          title={`Store mode: ${snapshot.store_mode}`}
        >
          {snapshot.store_mode}
        </span>
      </div>

      <div className="gary-header-right" style={{ flexWrap: "nowrap", flexShrink: 0 }}>
        {onOpenRadar ? (
          <button
            type="button"
            className={`gary-collision-pill gary-collision-pill--${collisionTone}`}
            onClick={onOpenRadar}
            aria-label={`${collisionCount} active file collisions. Open Radar view.`}
            title="Inspect CodeGraph collisions in Radar"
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

        {updateInfo?.update_available && onOpenUpdate ? (
          <button
            type="button"
            className="gary-update-pill"
            onClick={onOpenUpdate}
            title={`G.A.R.Y. v${updateInfo.latest_version} is available — click to update`}
            aria-label={`Update available: v${updateInfo.latest_version}. Open update dialog.`}
          >
            <DownloadIcon size={14} />
            <span>
              {updateInfo.auto_update_available
                ? `Update to v${updateInfo.latest_version}`
                : `v${updateInfo.latest_version} available`}
            </span>
          </button>
        ) : null}

        <button
          type="button"
          className="gary-btn gary-btn--secondary"
          aria-busy={isReindexing}
          disabled={isReindexing}
          title="Re-index CodeGraph symbols and collision radar"
          onClick={() => void handleReindex()}
        >
          <RefreshIcon className={isReindexing ? "gary-spin" : undefined} />
          <span>{isReindexing ? "Indexing…" : "Re-index"}</span>
        </button>

        <button
          type="button"
          className="gary-btn gary-btn--icon"
          aria-pressed={theme === "dark"}
          aria-label={themeTooltip}
          title={themeTooltip}
          style={{ width: 30, height: 30, padding: 0 }}
          onClick={onToggleTheme}
        >
          {theme === "dark" ? <SunIcon /> : <MoonIcon />}
        </button>

        <button
          type="button"
          className="gary-btn gary-btn--icon"
          aria-label="Open workflow settings"
          title="Workflow Settings"
          style={{ width: 30, height: 30, padding: 0 }}
          onClick={onOpenSettings}
        >
          <SettingsIcon />
        </button>
      </div>
    </header>
  );
}
