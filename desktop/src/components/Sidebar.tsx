import { allFindings, isSerious } from "../lib/security";
import { buildTaskMap, countStages, plural } from "../lib/tasks";
import type { DesktopSnapshot } from "../types/gary";
import { AlertIcon } from "./Icons";

export type DesktopTab = "home" | "tasks" | "files" | "review" | "security" | "map";

export interface SidebarProps {
  activeTab: DesktopTab;
  onSelectTab: (tab: DesktopTab) => void;
  snapshot: DesktopSnapshot;
}

export interface NavItemConfig {
  id: DesktopTab;
  label: string;
  hotkey: string;
  description: string;
  /** Extra words that find this view in the command palette. */
  keywords: string;
}

export const NAV_ITEMS: readonly NavItemConfig[] = [
  {
    id: "home",
    label: "Home",
    hotkey: "1",
    description: "What needs you now",
    keywords: "pulse watchtower sessions agents next actions progress",
  },
  {
    id: "tasks",
    label: "Tasks",
    hotkey: "2",
    description: "Board and plan",
    keywords: "board kanban plan roadmap waves dependencies starter prompt",
  },
  {
    id: "files",
    label: "Files",
    hotkey: "3",
    description: "Who is changing what",
    keywords: "radar codegraph locks collisions explorer",
  },
  {
    id: "review",
    label: "Review",
    hotkey: "4",
    description: "Check and merge work",
    keywords: "gate diff merge approve reject rethink",
  },
  {
    id: "security",
    label: "Security",
    hotkey: "5",
    description: "Problems and checks",
    keywords: "safe vulnerabilities secrets keys passwords scan findings owasp",
  },
  {
    id: "map",
    label: "Map",
    hotkey: "6",
    description: "The project in pictures",
    keywords: "grand blueprint features design overview picture document",
  },
];

export function Sidebar({ activeTab, onSelectTab, snapshot }: SidebarProps) {
  const counts = countStages(snapshot.tasks, buildTaskMap(snapshot.tasks));
  const total = snapshot.tasks.length;
  const collisions = snapshot.collisions.length;
  const mastermind = snapshot.sessions.find((s) => s.role === "mastermind" && s.is_alive);
  const pendingTakeover = snapshot.pending_takeover;

  const badges: Partial<Record<DesktopTab, { text: string; tone: string; label: string }>> = {};
  if (total > 0) {
    badges.tasks = {
      text: `${counts.done}/${total}`,
      tone: "info",
      label: `${counts.done} of ${total} tasks done`,
    };
  }
  if (collisions > 0) {
    badges.files = {
      text: `${collisions}`,
      tone: "alert",
      label: `${collisions} possible conflicts`,
    };
  }
  if (counts.review > 0) {
    badges.review = {
      text: `${counts.review}`,
      tone: "warn",
      label: `${counts.review} waiting for review`,
    };
  }

  const serious = allFindings(snapshot).filter((e) => isSerious(e.finding)).length;
  if (serious > 0) {
    badges.security = {
      text: `${serious}`,
      tone: "alert",
      label: plural(serious, "serious security problem"),
    };
  }

  return (
    <aside className="gary-sidebar" aria-label="Workspace navigation">
      <div className="gary-sidebar-brand">
        <span className="gary-brand-mark" aria-hidden="true">
          🐌
        </span>
        <div className="gary-brand-text">
          <span className="gary-brand-title">G.A.R.Y.</span>
          <span className="gary-brand-subtitle">Get Agents Ready for You</span>
        </div>
      </div>

      <nav className="gary-sidebar-nav" aria-label="Primary">
        <ul className="gary-nav-list">
          {NAV_ITEMS.map((item) => {
            const isActive = activeTab === item.id;
            const badge = badges[item.id];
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
                      aria-label={badge.label}
                      title={badge.label}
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

      <div className="gary-sidebar-footer">
        {pendingTakeover ? (
          <button
            type="button"
            className="gary-mastermind-pill gary-mastermind-pill--takeover"
            onClick={() => onSelectTab("home")}
          >
            <span className="gary-mastermind-pill__icon">
              <AlertIcon />
            </span>
            <span className="gary-mastermind-pill-body">
              <span className="gary-mastermind-pill-title">Handover request</span>
              <span className="gary-mastermind-pill-sub">
                {pendingTakeover.challenger_model || pendingTakeover.challenger_client}
              </span>
            </span>
          </button>
        ) : (
          <div
            className={`gary-mastermind-pill gary-mastermind-pill--${
              mastermind ? "active" : "offline"
            }`}
            title="The mastermind is the AI session that plans tasks and checks on the other agents."
          >
            <span
              className={`gary-status-dot gary-status-dot--${mastermind ? "live" : "idle"}`}
              aria-hidden="true"
            />
            <div className="gary-mastermind-pill-body">
              <span className="gary-mastermind-pill-title">
                {mastermind ? "Mastermind connected" : "No mastermind"}
              </span>
              <span className="gary-mastermind-pill-sub">
                {mastermind
                  ? (mastermind.model ?? mastermind.client_name)
                  : "Nobody is planning right now"}
              </span>
            </div>
          </div>
        )}
      </div>
    </aside>
  );
}
