import type { DesktopSnapshot } from "../types/gary";
import { AlertIcon, BookOpenIcon } from "./Icons";

export type DesktopTab = "pulse" | "board" | "radar" | "gate" | "plan" | "map";

export interface SidebarProps {
  activeTab: DesktopTab;
  onSelectTab: (tab: DesktopTab) => void;
  snapshot: DesktopSnapshot;
}

interface NavItemConfig {
  id: DesktopTab;
  label: string;
  hotkey: string;
  description: string;
}

const NAV_ITEMS: readonly NavItemConfig[] = [
  { id: "pulse", label: "Pulse", hotkey: "1", description: "Watchtower" },
  { id: "board", label: "Board", hotkey: "2", description: "Waves & Tasks" },
  { id: "radar", label: "Radar", hotkey: "3", description: "CodeGraph & Locks" },
  { id: "gate", label: "Gate", hotkey: "4", description: "Diff & Merge" },
  { id: "plan", label: "Plan", hotkey: "5", description: "Roadmap & Progress" },
  { id: "map", label: "Map", hotkey: "6", description: "The project in pictures" },
];

function getCount(snapshot: DesktopSnapshot, status: string): number {
  if (typeof snapshot.counts[status] === "number") {
    return snapshot.counts[status];
  }
  return snapshot.tasks.filter((task) => task.status === status).length;
}

export function Sidebar({ activeTab, onSelectTab, snapshot }: SidebarProps) {
  const reviewCount = getCount(snapshot, "review");
  const doneCount = getCount(snapshot, "done");
  const totalCount = snapshot.tasks.length;
  const inProgressCount = getCount(snapshot, "in_progress");
  const collisionCount = snapshot.collisions.length;
  const aliveSessionsCount = snapshot.sessions.filter((s) => s.is_alive).length;

  const liveMastermind = snapshot.sessions.find(
    (s) => s.role === "mastermind" && s.is_alive,
  );
  const pendingTakeover = snapshot.pending_takeover;

  const getTabBadge = (tab: DesktopTab): { text: string; tone: string } | null => {
    switch (tab) {
      case "pulse":
        return aliveSessionsCount > 0
          ? { text: `${aliveSessionsCount}`, tone: "live" }
          : null;
      case "board":
        return inProgressCount > 0
          ? { text: `${inProgressCount}`, tone: "info" }
          : null;
      case "radar":
        return collisionCount > 0
          ? { text: `${collisionCount}`, tone: "alert" }
          : null;
      case "gate":
        return reviewCount > 0
          ? { text: `${reviewCount}`, tone: "warn" }
          : null;
      case "plan":
        return totalCount > 0
          ? { text: `${doneCount}/${totalCount}`, tone: "info" }
          : null;
      case "map":
        return null;
    }
  };

  return (
    <aside className="gary-sidebar" aria-label="Workspace navigation">
      <div className="gary-sidebar-brand">
        <span className="gary-brand-mark" aria-hidden="true">
          🐌
        </span>
        <div className="gary-brand-text">
          <span className="gary-brand-title">G.A.R.Y.</span>
          <span className="gary-brand-subtitle">Watchtower</span>
        </div>
      </div>

      <nav className="gary-sidebar-nav" aria-label="Primary">
        <ul className="gary-nav-list">
          {NAV_ITEMS.map((item) => {
            const isActive = activeTab === item.id;
            const badge = getTabBadge(item.id);
            return (
              <li key={item.id} className="gary-nav-item">
                <button
                  type="button"
                  className={`gary-nav-btn ${isActive ? "gary-nav-btn--active" : ""}`}
                  aria-current={isActive ? "page" : undefined}
                  onClick={() => onSelectTab(item.id)}
                >
                  <kbd className="gary-kbd" aria-hidden="true">
                    {item.hotkey}
                  </kbd>
                  <span className="gary-nav-label-group">
                    <span className="gary-nav-label">{item.label}</span>
                    <span className="gary-nav-desc">{item.description}</span>
                  </span>
                  {badge ? (
                    <span
                      className={`gary-badge gary-badge--${badge.tone}`}
                      aria-label={`${badge.text} ${item.label} items`}
                    >
                      {badge.text}
                    </span>
                  ) : null}
                </button>
              </li>
            );
          })}
        </ul>
      </nav>

      <div
        className="gary-sidebar-footer"
        style={{ display: "flex", flexDirection: "column", gap: 8 }}
      >
        {snapshot.blueprint_path ? (
          <button
            type="button"
            className="gary-mastermind-pill"
            style={{
              cursor: "pointer",
              borderColor: "var(--gary-accent-border)",
              background: "var(--gary-accent-soft)",
            }}
            title={`Open ${snapshot.blueprint_path} in Map view`}
            onClick={() => onSelectTab("map")}
          >
            <span
              style={{
                color: "var(--gary-accent)",
                display: "inline-flex",
                flexShrink: 0,
              }}
            >
              <BookOpenIcon />
            </span>
            <span className="gary-mastermind-pill-body">
              <span className="gary-mastermind-pill-title">Blueprint ready</span>
              <span className="gary-mastermind-pill-sub">
                {snapshot.blueprint_path}
              </span>
            </span>
          </button>
        ) : null}

        {pendingTakeover ? (
          <button
            type="button"
            className="gary-mastermind-pill gary-mastermind-pill--takeover"
            onClick={() => onSelectTab("pulse")}
          >
            <span
              style={{
                color: "var(--gary-warn)",
                display: "inline-flex",
                flexShrink: 0,
              }}
            >
              <AlertIcon />
            </span>
            <span className="gary-mastermind-pill-body">
              <span className="gary-mastermind-pill-title">Overtake Pending</span>
              <span className="gary-mastermind-pill-sub">
                {pendingTakeover.challenger_model || pendingTakeover.challenger_client}
              </span>
            </span>
          </button>
        ) : liveMastermind ? (
          <div className="gary-mastermind-pill gary-mastermind-pill--active">
            <span className="gary-status-dot gary-status-dot--live" aria-hidden="true" />
            <div className="gary-mastermind-pill-body">
              <span className="gary-mastermind-pill-title">Mastermind Active</span>
              <span className="gary-mastermind-pill-sub">
                {liveMastermind.model ?? liveMastermind.client_name}
              </span>
            </div>
          </div>
        ) : (
          <div className="gary-mastermind-pill gary-mastermind-pill--offline">
            <span className="gary-status-dot gary-status-dot--idle" aria-hidden="true" />
            <div className="gary-mastermind-pill-body">
              <span className="gary-mastermind-pill-title">Mastermind Offline</span>
              <span className="gary-mastermind-pill-sub">
                Rev #{snapshot.mastermind_doc.revision}
              </span>
            </div>
          </div>
        )}
      </div>
    </aside>
  );
}
