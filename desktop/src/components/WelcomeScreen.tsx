import type { ReactNode } from "react";
import type { ProjectEntryDto, StoreMode } from "../types/gary";
import { OpenRepoForm } from "./OpenRepoForm";

export interface WelcomeScreenProps {
  /** Set when the last project could not be loaded, as opposed to a first run. */
  loadFailed: boolean;
  projects: ProjectEntryDto[];
  onRetry: () => void;
  onSelectProject: (repoPath: string) => Promise<unknown>;
  onInitProject: (repoPath: string, mode: StoreMode) => Promise<unknown>;
  onPickFolder?: () => Promise<string | null>;
  onNotify?: (message: string) => void;
  updateSlot?: ReactNode;
}

const STEPS = [
  {
    title: "Describe what you want",
    text: "One AI session, the mastermind, turns your goal into a plan of small tasks.",
  },
  {
    title: "Agents build it side by side",
    text: "Each agent works in its own copy of the code, so they don't overwrite each other.",
  },
  {
    title: "You review and merge",
    text: "Read the changes for each task here, then approve them or send them back.",
  },
];

/** Shown until a project is open: on first run, or when loading one fails. */
export function WelcomeScreen({
  loadFailed,
  projects,
  onRetry,
  onSelectProject,
  onInitProject,
  onPickFolder,
  onNotify,
  updateSlot,
}: WelcomeScreenProps) {
  const recent = [...projects]
    .sort((a, b) => b.last_opened_ms - a.last_opened_ms)
    .slice(0, 5);

  return (
    <main className="gary-boot-screen gary-welcome">
      <div className="gary-welcome__inner">
        <header className="gary-welcome__intro">
          <span className="gary-boot-snail" aria-hidden="true">
            🐌
          </span>
          <h1 className="gary-welcome__title">
            {loadFailed ? "Gary couldn't load your project" : "Welcome to Gary"}
          </h1>
          <p className="gary-welcome__lead">
            {loadFailed
              ? "Try again, or open a different project."
              : "Gary helps several AI coding agents work on one project without getting in each other's way."}
          </p>
          {updateSlot}
        </header>

        <section className="gary-panel gary-welcome__open" aria-label="Open a project">
          {loadFailed ? (
            <button type="button" className="gary-btn gary-btn--primary" onClick={onRetry}>
              Retry Connection
            </button>
          ) : (
            <h2 className="gary-panel-title">Open a project to start</h2>
          )}
          <OpenRepoForm
            onInitProject={onInitProject}
            onPickFolder={onPickFolder}
            onNotify={onNotify}
          />
          {recent.length > 0 ? (
            <div className="gary-welcome__recent">
              <h3>Recent projects</h3>
              <ul>
                {recent.map((p) => (
                  <li key={p.path}>
                    <button
                      type="button"
                      className="gary-welcome__recent-btn"
                      onClick={() => {
                        // A failure is shown by the error banner.
                        onSelectProject(p.path).catch(() => {});
                      }}
                    >
                      <strong>{p.name}</strong>
                      <span title={p.path}>{p.path}</span>
                    </button>
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
        </section>

        {loadFailed ? null : (
          <ol className="gary-welcome__steps" aria-label="How Gary works">
            {STEPS.map((step) => (
              <li key={step.title}>
                <strong>{step.title}</strong>
                <span>{step.text}</span>
              </li>
            ))}
          </ol>
        )}
      </div>
    </main>
  );
}
