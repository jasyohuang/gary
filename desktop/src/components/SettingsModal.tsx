import {
  useEffect,
  useId,
  useRef,
  useState,
  type FormEvent,
  type KeyboardEvent,
} from "react";
import type { WorkflowConfigDto } from "../types/gary";

export interface SettingsModalProps {
  open: boolean;
  config: WorkflowConfigDto;
  onSave: (config: WorkflowConfigDto) => void | Promise<WorkflowConfigDto | void>;
  onClose: () => void;
}

export function SettingsModal({
  open,
  config,
  onSave,
  onClose,
}: SettingsModalProps) {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const titleId = useId();
  const maxWorkersId = useId();
  const llmInputId = useId();
  const testCommandId = useId();
  const notesId = useId();
  const notesHintId = useId();

  const [reviewMode, setReviewMode] = useState(config.review_mode);
  const [mergePolicy, setMergePolicy] = useState(config.merge_policy);
  const [maxParallelWorkers, setMaxParallelWorkers] = useState(
    config.max_parallel_workers,
  );
  const [preferredLlms, setPreferredLlms] = useState<string[]>(
    config.preferred_llms,
  );
  const [llmDraft, setLlmDraft] = useState("");
  const [testCommand, setTestCommand] = useState(config.test_command);
  const [projectNotes, setProjectNotes] = useState(config.project_notes);

  const [securityPolicy, setSecurityPolicy] = useState(config.security_policy);

  const [saving, setSaving] = useState(false);
  const [errorMessage, setErrorMessage] = useState<string | null>(null);

  useEffect(() => {
    if (open) {
      setReviewMode(config.review_mode || "human_triggered");
      setMergePolicy(config.merge_policy || "tui_gate");
      setMaxParallelWorkers(Math.max(1, config.max_parallel_workers || 1));
      setPreferredLlms(config.preferred_llms ?? []);
      setLlmDraft("");
      setTestCommand(config.test_command ?? "");
      setProjectNotes(config.project_notes ?? "");
      setSecurityPolicy(config.security_policy || "block");
      setErrorMessage(null);
    }
  }, [open, config]);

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

  function addLlmTokens(raw: string) {
    const items = raw
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    if (items.length === 0) return;
    setPreferredLlms((prev) => {
      const next = [...prev];
      for (const item of items) {
        if (!next.includes(item)) {
          next.push(item);
        }
      }
      return next;
    });
    setLlmDraft("");
  }

  function handleLlmKeyDown(event: KeyboardEvent<HTMLInputElement>) {
    if (event.key === "Enter" && !event.nativeEvent.isComposing) {
      event.preventDefault();
      addLlmTokens(llmDraft);
    }
  }

  function removeLlm(target: string) {
    setPreferredLlms((prev) => prev.filter((item) => item !== target));
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving) return;

    const pendingItems = llmDraft
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    const mergedLlms = [...preferredLlms];
    for (const item of pendingItems) {
      if (!mergedLlms.includes(item)) {
        mergedLlms.push(item);
      }
    }

    const nextConfig: WorkflowConfigDto = {
      review_mode: reviewMode,
      merge_policy: mergePolicy,
      max_parallel_workers: Math.max(1, Math.floor(Number(maxParallelWorkers) || 1)),
      preferred_llms: mergedLlms,
      test_command: testCommand.trim(),
      project_notes: projectNotes,
      security_policy: securityPolicy,
    };

    try {
      setSaving(true);
      setErrorMessage(null);
      await onSave(nextConfig);
      onClose();
    } catch (err) {
      setErrorMessage(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  return (
    <dialog
      ref={dialogRef}
      className="gary-modal"
      aria-labelledby={titleId}
      onCancel={(e) => {
        e.preventDefault();
        if (!saving) {
          onClose();
        }
      }}
    >
      <div className="gary-modal-surface">
        <div className="gary-modal-header">
          <div>
            <h1 id={titleId} className="gary-modal-title">
              Workflow Settings
            </h1>
            <p className="gary-modal-subtitle">
              How finished work is checked and merged, and what every agent should know.
            </p>
          </div>
          <button
            type="button"
            className="gary-btn gary-btn--ghost gary-modal-close"
            aria-label="Close workflow settings"
            disabled={saving}
            onClick={onClose}
          >
            ✕
          </button>
        </div>

        <form className="gary-settings-form" onSubmit={(e) => void handleSubmit(e)}>
          {errorMessage ? (
            <div className="gary-form-error" role="alert">
              {errorMessage}
            </div>
          ) : null}

          <fieldset className="gary-fieldset">
            <legend className="gary-legend">Review Mode</legend>
            <div className="gary-radio-group">
              <div className="gary-radio-option">
                <input
                  id="review-mode-human"
                  type="radio"
                  name="review_mode"
                  value="human_triggered"
                  checked={reviewMode === "human_triggered"}
                  onChange={() => setReviewMode("human_triggered")}
                />
                <label htmlFor="review-mode-human">
                  <strong>Human Triggered</strong>
                  <span>The mastermind checks finished work when you ask it to</span>
                </label>
              </div>
              <div className="gary-radio-option">
                <input
                  id="review-mode-auto"
                  type="radio"
                  name="review_mode"
                  value="auto_watch"
                  checked={reviewMode === "auto_watch"}
                  onChange={() => setReviewMode("auto_watch")}
                />
                <label htmlFor="review-mode-auto">
                  <strong>Auto Watch</strong>
                  <span>The mastermind checks finished work as it comes in</span>
                </label>
              </div>
            </div>
          </fieldset>

          <fieldset className="gary-fieldset">
            <legend className="gary-legend">Merge Policy</legend>
            <div className="gary-radio-group">
              <div className="gary-radio-option">
                <input
                  id="merge-policy-tui"
                  type="radio"
                  name="merge_policy"
                  value="tui_gate"
                  checked={mergePolicy === "tui_gate"}
                  onChange={() => setMergePolicy("tui_gate")}
                />
                <label htmlFor="merge-policy-tui">
                  <strong>You Approve</strong>
                  <span>Only you can merge, in Review</span>
                </label>
              </div>
              <div className="gary-radio-option">
                <input
                  id="merge-policy-mastermind"
                  type="radio"
                  name="merge_policy"
                  value="mastermind_approve"
                  checked={mergePolicy === "mastermind_approve"}
                  onChange={() => setMergePolicy("mastermind_approve")}
                />
                <label htmlFor="merge-policy-mastermind">
                  <strong>Mastermind Approve</strong>
                  <span>The mastermind can merge without asking you</span>
                </label>
              </div>
            </div>
          </fieldset>

          <fieldset className="gary-fieldset">
            <legend className="gary-legend">Security problems</legend>
            <div className="gary-radio-group">
              <div className="gary-radio-option">
                <input
                  id="security-policy-block"
                  type="radio"
                  name="security_policy"
                  value="block"
                  checked={securityPolicy !== "warn"}
                  onChange={() => setSecurityPolicy("block")}
                />
                <label htmlFor="security-policy-block">
                  <strong>Stop serious ones</strong>
                  <span>Leaked keys and serious flaws can't be merged unless you say why</span>
                </label>
              </div>
              <div className="gary-radio-option">
                <input
                  id="security-policy-warn"
                  type="radio"
                  name="security_policy"
                  value="warn"
                  checked={securityPolicy === "warn"}
                  onChange={() => setSecurityPolicy("warn")}
                />
                <label htmlFor="security-policy-warn">
                  <strong>Only warn</strong>
                  <span>Everything can be merged, and problems are only shown</span>
                </label>
              </div>
            </div>
          </fieldset>

          <div className="gary-form-field">
            <label htmlFor={maxWorkersId} className="gary-label">
              Agents working at the same time
            </label>
            <input
              id={maxWorkersId}
              name="max_parallel_workers"
              type="number"
              min={1}
              max={16}
              required
              className="gary-input"
              value={maxParallelWorkers}
              onChange={(e) =>
                setMaxParallelWorkers(Math.max(1, Number(e.target.value) || 1))
              }
            />
          </div>

          <div className="gary-form-field">
            <label htmlFor={llmInputId} className="gary-label">
              Preferred LLMs / CLIs
            </label>
            <div className="gary-llm-input-row">
              <input
                id={llmInputId}
                name="preferred_llms_draft"
                type="text"
                className="gary-input"
                placeholder="e.g. Claude Code, Codex, Antigravity"
                autoCorrect="off"
                autoCapitalize="none"
                spellCheck={false}
                value={llmDraft}
                onChange={(e) => setLlmDraft(e.target.value)}
                onKeyDown={handleLlmKeyDown}
              />
              <button
                type="button"
                className="gary-btn gary-btn--secondary"
                onClick={() => addLlmTokens(llmDraft)}
              >
                Add
              </button>
            </div>
            {preferredLlms.length > 0 ? (
              <ul className="gary-chip-list" aria-label="Preferred LLMs">
                {preferredLlms.map((llm) => (
                  <li key={llm} className="gary-chip">
                    <span>{llm}</span>
                    <button
                      type="button"
                      className="gary-chip-remove"
                      aria-label={`Remove ${llm}`}
                      onClick={() => removeLlm(llm)}
                    >
                      ✕
                    </button>
                  </li>
                ))}
              </ul>
            ) : null}
          </div>

          <div className="gary-form-field">
            <label htmlFor={testCommandId} className="gary-label">
              Test command
            </label>
            <input
              id={testCommandId}
              name="test_command"
              type="text"
              className="gary-input"
              placeholder="e.g. cargo test"
              autoCorrect="off"
              autoCapitalize="none"
              spellCheck={false}
              value={testCommand}
              onChange={(e) => setTestCommand(e.target.value)}
            />
          </div>

          <div className="gary-form-field">
            <label htmlFor={notesId} className="gary-label">
              Project Notes
            </label>
            <span id={notesHintId} className="gary-field-hint">
              Shared conventions or instructions surfaced to Mastermind and Workers.
            </span>
            <textarea
              id={notesId}
              name="project_notes"
              rows={4}
              className="gary-textarea"
              aria-describedby={notesHintId}
              value={projectNotes}
              onChange={(e) => setProjectNotes(e.target.value)}
            />
          </div>

          <div className="gary-modal-footer">
            <button
              type="button"
              className="gary-btn gary-btn--ghost"
              disabled={saving}
              onClick={onClose}
            >
              Cancel
            </button>
            <button
              type="submit"
              className="gary-btn gary-btn--primary"
              disabled={saving}
            >
              {saving ? "Saving…" : "Save Changes"}
            </button>
          </div>
        </form>
      </div>
    </dialog>
  );
}
