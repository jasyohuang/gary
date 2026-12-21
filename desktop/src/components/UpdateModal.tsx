import { useEffect, useId, useRef, useState } from "react";
import type {
  CliUpdateResultDto,
  UpdateCheckDto,
  UpdateProgressDto,
} from "../types/gary";
import { CheckIcon, CloseIcon, DownloadIcon, RefreshIcon } from "./Icons";

export interface UpdateModalProps {
  open: boolean;
  updateInfo: UpdateCheckDto | null;
  checking: boolean;
  updatingCli: boolean;
  installingUpdate: boolean;
  updateProgress: UpdateProgressDto | null;
  initialError?: string | null;
  onCheckAgain: () => Promise<UpdateCheckDto | null>;
  onOpenUrl: (url: string) => Promise<void>;
  onUpdateCli: () => Promise<CliUpdateResultDto>;
  onInstallUpdate: (includeCli: boolean) => Promise<void>;
  onNotify?: (message: string) => void;
  onClose: () => void;
}

export function UpdateModal({
  open,
  updateInfo,
  checking,
  updatingCli,
  installingUpdate,
  updateProgress,
  initialError = null,
  onCheckAgain,
  onOpenUrl,
  onUpdateCli,
  onInstallUpdate,
  onNotify,
  onClose,
}: UpdateModalProps) {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const titleId = useId();

  const [cliResult, setCliResult] = useState<CliUpdateResultDto | null>(null);
  const [errorMessage, setErrorMessage] = useState<string | null>(initialError);
  const [includeCli, setIncludeCli] = useState<boolean>(true);

  useEffect(() => {
    if (open) {
      setErrorMessage(initialError ?? null);
    } else {
      setCliResult(null);
      setErrorMessage(null);
    }
  }, [open, initialError]);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    if (open) {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else if (dialog.open) {
      dialog.close();
    }
  }, [open]);

  async function handleCheckAgain() {
    if (checking) return;
    setErrorMessage(null);
    try {
      const info = await onCheckAgain();
      if (info && !info.update_available) {
        onNotify?.(`G.A.R.Y. v${info.current_version} is up to date`);
      }
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleDownloadDesktop() {
    const targetUrl =
      updateInfo?.desktop_download_url ??
      updateInfo?.release_url ??
      "https://github.com/jasyohuang/gary/releases";
    setErrorMessage(null);
    try {
      await onOpenUrl(targetUrl);
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleOpenReleasePage() {
    const targetUrl =
      updateInfo?.release_url ?? "https://github.com/jasyohuang/gary/releases";
    setErrorMessage(null);
    try {
      await onOpenUrl(targetUrl);
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleUpdateCli() {
    if (updatingCli) return;
    setErrorMessage(null);
    try {
      const res = await onUpdateCli();
      setCliResult(res);
      if (res.already_up_to_date) {
        onNotify?.(`gary CLI v${res.new_version} is already up to date`);
      } else {
        onNotify?.(`Updated gary CLI to v${res.new_version}`);
      }
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleInstallUpdate() {
    if (installingUpdate || updatingCli) return;
    setErrorMessage(null);
    try {
      await onInstallUpdate(includeCli);
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    }
  }

  function requestClose() {
    if (installingUpdate) return;
    onClose();
  }

  const publishedDate = updateInfo?.published_at
    ? new Date(updateInfo.published_at).toLocaleDateString(undefined, {
        year: "numeric",
        month: "short",
        day: "numeric",
      })
    : null;

  const canAutoUpdate = Boolean(
    updateInfo?.update_available && updateInfo?.auto_update_available,
  );
  const desktopLabel = updateInfo?.desktop_asset_name
    ? `Download ${updateInfo.desktop_asset_name}`
    : "Download Desktop Installer";
  const progressPercent = updateProgress?.percent ?? null;

  return (
    <dialog
      ref={dialogRef}
      className="gary-modal"
      aria-labelledby={titleId}
      onCancel={(e) => {
        e.preventDefault();
        requestClose();
      }}
      onClick={(e) => {
        if (e.target === dialogRef.current) {
          requestClose();
        }
      }}
    >
      <div className="gary-modal-surface">
        <header className="gary-modal-header">
          <div>
            <h2 id={titleId} className="gary-modal-title">
              G.A.R.Y. Release Updates
            </h2>
            <p className="gary-modal-subtitle">
              {canAutoUpdate
                ? "Signed update verified — update G.A.R.Y. Desktop, CLI & AI skills in one click."
                : "Check GitHub Releases, download the desktop installer, or upgrade your `gary` CLI & skills in-place."}
            </p>
          </div>
          <button
            type="button"
            className="gary-btn gary-btn--icon gary-modal-close"
            aria-label="Close update dialog"
            disabled={installingUpdate}
            onClick={requestClose}
          >
            <CloseIcon size={15} />
          </button>
        </header>

        <div className="gary-modal__body">
          {errorMessage ? (
            <div className="gary-form-error" role="alert">
              {errorMessage}
            </div>
          ) : null}

          {updateInfo ? (
            <>
              <div className="gary-update-versions">
                <div className="gary-update-version-badges">
                  <span className="gary-pill">
                    Installed v{updateInfo.current_version}
                  </span>
                  {updateInfo.update_available ? (
                    <>
                      <span className="gary-update-arrow" aria-hidden="true">
                        →
                      </span>
                      <span className="gary-pill gary-pill--accent">
                        Latest v{updateInfo.latest_version}
                      </span>
                    </>
                  ) : (
                    <span className="gary-pill gary-pill--success">
                      Up to date (v{updateInfo.latest_version})
                    </span>
                  )}
                </div>
                {publishedDate ? (
                  <span className="gary-update-date">Published {publishedDate}</span>
                ) : null}
              </div>

              {updateInfo.release_notes.trim() ? (
                <div className="gary-field">
                  <span className="gary-field__label">
                    Release Notes ({updateInfo.latest_tag})
                  </span>
                  <pre className="gary-update-notes">
                    {updateInfo.release_notes.trim()}
                  </pre>
                </div>
              ) : null}
            </>
          ) : (
            <p className="gary-modal__hint">
              {checking
                ? "Checking GitHub Releases…"
                : "No release check loaded yet. Click Check Again to query GitHub Releases."}
            </p>
          )}

          {cliResult ? (
            <div className="gary-update-status" role="status">
              <div className="gary-update-status__title">
                <CheckIcon size={15} />
                <strong>
                  {cliResult.already_up_to_date
                    ? `gary CLI v${cliResult.new_version} is already up to date`
                    : `Updated gary CLI: v${cliResult.previous_version} → v${cliResult.new_version}`}
                </strong>
              </div>
              <div className="gary-update-status__meta">
                <span>Path: {cliResult.installed_path}</span>
                {cliResult.sha256_verified ? <span> · SHA-256 verified</span> : null}
                {cliResult.skills_refreshed ? <span> · Skills refreshed</span> : null}
              </div>
              {cliResult.note ? (
                <p className="gary-update-status__note">{cliResult.note}</p>
              ) : null}
            </div>
          ) : null}

          {updateInfo?.update_available && !updateInfo.auto_update_available && updateInfo.auto_update_reason ? (
            <p className="gary-update-fallback-note" role="note">
              {updateInfo.auto_update_reason}
            </p>
          ) : null}

          {canAutoUpdate ? (
            <label className="gary-update-checkbox">
              <input
                type="checkbox"
                checked={includeCli}
                disabled={installingUpdate}
                onChange={(e) => setIncludeCli(e.target.checked)}
              />
              <span>Also update `gary` CLI &amp; AI skills</span>
            </label>
          ) : null}

          {installingUpdate ? (
            <div className="gary-update-progress" role="status" aria-live="polite">
              <div className="gary-update-progress__head">
                <span>{updateProgress?.message ?? "Preparing update…"}</span>
                {progressPercent !== null ? (
                  <span className="gary-update-progress__pct">{progressPercent}%</span>
                ) : null}
              </div>
              <div className="gary-update-progress__track" aria-hidden="true">
                <div
                  className={`gary-update-progress__fill${
                    progressPercent === null ? " gary-update-progress__fill--indeterminate" : ""
                  }`}
                  style={
                    progressPercent !== null ? { width: `${progressPercent}%` } : undefined
                  }
                />
              </div>
            </div>
          ) : null}

          <div className="gary-update-actions">
            {canAutoUpdate ? (
              <>
                <button
                  type="button"
                  className="gary-btn gary-btn--primary"
                  disabled={installingUpdate || updatingCli}
                  aria-busy={installingUpdate}
                  onClick={() => void handleInstallUpdate()}
                >
                  <RefreshIcon
                    className={installingUpdate ? "gary-spin" : undefined}
                    size={15}
                  />
                  <span>
                    {installingUpdate
                      ? "Updating & Restarting…"
                      : `Update & Restart (v${updateInfo?.latest_version})`}
                  </span>
                </button>
                <button
                  type="button"
                  className="gary-btn gary-btn--ghost"
                  disabled={installingUpdate}
                  onClick={() => void handleDownloadDesktop()}
                >
                  <DownloadIcon size={15} />
                  <span>Download Installer</span>
                </button>
              </>
            ) : (
              <>
                <button
                  type="button"
                  className="gary-btn gary-btn--primary"
                  disabled={installingUpdate}
                  onClick={() => void handleDownloadDesktop()}
                >
                  <DownloadIcon size={15} />
                  <span>{desktopLabel}</span>
                </button>

                <button
                  type="button"
                  className="gary-btn gary-btn--secondary"
                  disabled={updatingCli || installingUpdate}
                  aria-busy={updatingCli}
                  onClick={() => void handleUpdateCli()}
                >
                  <RefreshIcon className={updatingCli ? "gary-spin" : undefined} size={15} />
                  <span>
                    {updatingCli
                      ? "Updating CLI & Skills…"
                      : "Update `gary` CLI & Skills"}
                  </span>
                </button>
              </>
            )}
          </div>

          <footer className="gary-modal-footer gary-update-footer">
            <div className="gary-update-footer__left">
              <button
                type="button"
                className="gary-btn gary-btn--ghost"
                disabled={checking || installingUpdate}
                onClick={() => void handleCheckAgain()}
              >
                <RefreshIcon className={checking ? "gary-spin" : undefined} size={14} />
                <span>{checking ? "Checking…" : "Check Again"}</span>
              </button>
              <button
                type="button"
                className="gary-btn gary-btn--ghost"
                disabled={installingUpdate}
                onClick={() => void handleOpenReleasePage()}
              >
                Open Release Page
              </button>
            </div>
            <button
              type="button"
              className="gary-btn gary-btn--secondary"
              disabled={installingUpdate}
              onClick={requestClose}
            >
              Close
            </button>
          </footer>
        </div>
      </div>
    </dialog>
  );
}
