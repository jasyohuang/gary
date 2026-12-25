import type { DesktopSnapshot, StoreMode, UpdateCheckDto } from "../types/gary";
import { MoonIcon, SettingsIcon, SunIcon } from "./Icons";
import { ProjectSwitcher } from "./ProjectSwitcher";
import { UpdatePill } from "./UpdatePill";

export interface HeaderProps {
  snapshot: DesktopSnapshot;
  theme: "dark" | "light";
  onToggleTheme: () => void;
  onSelectProject: (repoPath: string) => void | Promise<void>;
  onOpenSettings: () => void;
  onOpenFiles: () => void;
  onInitProject: (repoPath: string, mode?: StoreMode) => Promise<unknown>;
  onPickFolder?: () => Promise<string | null>;
  onNotify?: (message: string) => void;
  updateInfo?: UpdateCheckDto | null;
  onOpenUpdate?: () => void;
}

export function Header({
  snapshot,
  theme,
  onToggleTheme,
  onSelectProject,
  onOpenSettings,
  onOpenFiles,
  onInitProject,
  onPickFolder,
  onNotify,
  updateInfo,
  onOpenUpdate,
}: HeaderProps) {
  const collisionCount = snapshot.collisions.length;
  const hasRedCollision = snapshot.collisions.some((c) => c.severity === "red");
  const collisionTone = hasRedCollision ? "red" : "amber";
  const themeTooltip = `Switch to ${theme === "dark" ? "light" : "dark"} theme`;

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
          onPickFolder={onPickFolder}
          onNotify={onNotify}
        />
      </div>

      <div className="gary-header-right" style={{ flexWrap: "nowrap", flexShrink: 0 }}>
        {collisionCount > 0 ? (
          <button
            type="button"
            className={`gary-collision-pill gary-collision-pill--${collisionTone}`}
            onClick={onOpenFiles}
            title="Two tasks are changing the same or related files. Show them."
          >
            <span className="gary-collision-dot" aria-hidden="true" />
            <span>
              {collisionCount} possible conflict{collisionCount === 1 ? "" : "s"}
            </span>
          </button>
        ) : null}

        <UpdatePill updateInfo={updateInfo} onOpenUpdate={onOpenUpdate} />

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
