import { useEffect, useId, useRef } from "react";
import type { TakeoverRequestDto } from "../types/gary";
import { AlertIcon, ArrowRightIcon, CheckIcon, CloseIcon } from "./Icons";

export interface TakeoverModalProps {
  open: boolean;
  request: TakeoverRequestDto | null;
  busy: "approve" | "deny" | null;
  onApprove: (requestId: number) => void | Promise<void>;
  onDeny: (requestId: number) => void | Promise<void>;
  onDefer: () => void;
}

export function TakeoverModal({
  open,
  request,
  busy,
  onApprove,
  onDeny,
  onDefer,
}: TakeoverModalProps) {
  const dialogRef = useRef<HTMLDialogElement | null>(null);
  const titleId = useId();

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;

    if (open && request) {
      if (!dialog.open) {
        dialog.showModal();
      }
    } else if (dialog.open) {
      dialog.close();
    }
  }, [open, request]);

  if (!request) return null;

  return (
    <dialog
      ref={dialogRef}
      className="gary-modal gary-takeover-modal"
      aria-labelledby={titleId}
      onCancel={(e) => {
        e.preventDefault();
        onDefer();
      }}
      onClick={(e) => {
        if (e.target === dialogRef.current) {
          onDefer();
        }
      }}
    >
      <div className="gary-modal-surface">
        <header className="gary-modal-header">
          <div>
            <div className="gary-takeover-modal__eyebrow">
              <AlertIcon size={15} />
              <span>Single-Mastermind Gate</span>
              <span className="gary-pill gary-pill--warn">#{request.request_id}</span>
            </div>
            <h2 id={titleId} className="gary-modal-title">
              Mastermind Handover Request
            </h2>
            <p className="gary-modal-subtitle">
              Approve or deny transferring the active Mastermind lease to the incoming session.
            </p>
          </div>
          <button
            type="button"
            className="gary-btn gary-btn--icon gary-modal-close"
            aria-label="Decide later"
            onClick={onDefer}
          >
            <CloseIcon size={15} />
          </button>
        </header>

        <div className="gary-modal__body">
          <div className="gary-takeover-transfer">
            <div className="gary-takeover-party">
              <span className="gary-takeover-party__label">Current Mastermind</span>
              <strong className="gary-takeover-party__client">{request.current_client}</strong>
              <span className="gary-takeover-party__model">
                {request.current_model ?? "unknown model"}
              </span>
              <span className="gary-takeover-party__id">
                ID {request.current_session_id.slice(0, 8)}
              </span>
            </div>

            <div className="gary-takeover-transfer__arrow" aria-hidden="true">
              <ArrowRightIcon size={18} />
            </div>

            <div className="gary-takeover-party gary-takeover-party--incoming">
              <span className="gary-takeover-party__label">Incoming Session</span>
              <strong className="gary-takeover-party__client">
                {request.challenger_client}
              </strong>
              <span className="gary-takeover-party__model">{request.challenger_model}</span>
              <span className="gary-takeover-party__id">
                ID {request.challenger_session_id.slice(0, 8)}
              </span>
            </div>
          </div>

          {request.reason.trim() ? (
            <div className="gary-takeover-reason">
              <span className="gary-field__label">Reason</span>
              <p>{request.reason}</p>
            </div>
          ) : null}

          <p className="gary-modal__hint">
            Only one Mastermind can be active per repository. Approving transfers the lease
            and logs the handover in <code className="gary-code-inline">mastermind_log</code>.
          </p>

          <footer className="gary-modal-footer gary-update-footer">
            <button
              type="button"
              className="gary-btn gary-btn--ghost"
              disabled={busy !== null}
              onClick={onDefer}
            >
              Decide Later
            </button>
            <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
              <button
                type="button"
                className="gary-btn gary-btn--danger"
                disabled={busy !== null}
                onClick={() => void onDeny(request.request_id)}
              >
                <CloseIcon size={14} />
                <span>{busy === "deny" ? "Denying…" : "Deny Handover"}</span>
              </button>
              <button
                type="button"
                className="gary-btn gary-btn--primary"
                disabled={busy !== null}
                onClick={() => void onApprove(request.request_id)}
              >
                <CheckIcon size={14} />
                <span>{busy === "approve" ? "Approving…" : "Approve Handover"}</span>
              </button>
            </div>
          </footer>
        </div>
      </div>
    </dialog>
  );
}
