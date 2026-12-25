import { useState, type FormEvent } from "react";
import type { StoreMode } from "../types/gary";
import { FolderPlusIcon } from "./Icons";

export interface OpenRepoFormProps {
  onInitProject: (repoPath: string, mode: StoreMode) => Promise<unknown>;
  /** Opens the system folder dialog. Omit where there is none. */
  onPickFolder?: () => Promise<string | null>;
  onNotify?: (message: string) => void;
}

/** Choose a repository from disk, or type its path. */
export function OpenRepoForm({ onInitProject, onPickFolder, onNotify }: OpenRepoFormProps) {
  const [path, setPath] = useState("");
  const [mode, setMode] = useState<StoreMode>("global");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);

  async function open(repoPath: string) {
    setBusy(true);
    setError(null);
    try {
      await onInitProject(repoPath, mode);
      setPath("");
      onNotify?.(`Opened ${repoPath}`);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setBusy(false);
    }
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (busy) return;
    const trimmed = path.trim();
    if (!trimmed) {
      setError("Enter an absolute path to a Git repository.");
      return;
    }
    void open(trimmed);
  }

  async function handlePick() {
    if (!onPickFolder || busy) return;
    setError(null);
    try {
      const picked = await onPickFolder();
      if (!picked) return;
      setPath(picked);
      await open(picked);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  return (
    <form className="gary-open-repo" onSubmit={handleSubmit}>
      {onPickFolder ? (
        <>
          <button
            type="button"
            className="gary-btn gary-btn--primary gary-open-repo__pick"
            disabled={busy}
            onClick={() => void handlePick()}
          >
            <FolderPlusIcon size={15} />
            <span>{busy ? "Opening…" : "Choose a project folder…"}</span>
          </button>
          <span className="gary-open-repo__or">or enter its path</span>
        </>
      ) : null}

      <div className="gary-open-repo__path">
        <input
          type="text"
          className="gary-input"
          placeholder="/path/to/your/project"
          aria-label="Repository path"
          value={path}
          disabled={busy}
          onChange={(e) => {
            setPath(e.target.value);
            setError(null);
          }}
        />
        <button type="submit" className="gary-btn gary-btn--secondary" disabled={busy}>
          {busy ? "Opening…" : "Open"}
        </button>
      </div>

      <div className="gary-open-repo__store">
        <span>
          {mode === "global"
            ? "Gary keeps its data outside your project."
            : "Gary keeps its data in a .gary folder inside your project."}
        </span>
        <div className="gary-segmented-control" role="group" aria-label="Where Gary keeps its data">
          {(["global", "local"] as const).map((option) => (
            <button
              key={option}
              type="button"
              className={`gary-segmented-btn${
                mode === option ? " gary-segmented-btn--active" : ""
              }`}
              aria-pressed={mode === option}
              disabled={busy}
              onClick={() => setMode(option)}
            >
              {option === "global" ? "Outside" : "Inside"}
            </button>
          ))}
        </div>
      </div>

      {busy ? (
        <p className="gary-open-repo__hint" role="status">
          Reading your code. Large projects can take a minute.
        </p>
      ) : null}
      {error ? (
        <div className="gary-alert gary-alert--red" role="alert">
          {error}
        </div>
      ) : null}
    </form>
  );
}
