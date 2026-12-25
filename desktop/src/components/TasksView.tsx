import type { DesktopSnapshot, StarterPromptDto } from "../types/gary";
import { BoardView } from "./BoardView";
import { PlanView } from "./PlanView";

export type TasksMode = "board" | "plan" | "dependencies";

const MODES: ReadonlyArray<{ id: TasksMode; label: string; hint: string }> = [
  { id: "board", label: "Board", hint: "Tasks grouped by what they need next" },
  { id: "plan", label: "Plan", hint: "The order of work, with progress for each step" },
  { id: "dependencies", label: "Dependencies", hint: "Which tasks wait for which" },
];

export interface TasksViewProps {
  snapshot: DesktopSnapshot;
  mode: TasksMode;
  onModeChange: (mode: TasksMode) => void;
  onFetchStarterPrompt: (taskId: string) => Promise<StarterPromptDto>;
  onRethinkTask: (taskId: string, note: string) => Promise<void>;
  onInspectTask: (taskId: string, preferredTab?: "tasks" | "review") => void;
  focusedTaskId?: string | null;
  onClearFocusedTask?: () => void;
  onOpenMap: () => void;
  onNotify?: (message: string) => void;
}

/** One home for tasks: the board, the plan and the dependency chart. */
export function TasksView({
  snapshot,
  mode,
  onModeChange,
  onFetchStarterPrompt,
  onRethinkTask,
  onInspectTask,
  focusedTaskId,
  onClearFocusedTask,
  onOpenMap,
  onNotify,
}: TasksViewProps) {
  const switcher = (
    <div className="gary-segmented-control" role="tablist" aria-label="Task layout">
      {MODES.map((m) => (
        <button
          key={m.id}
          type="button"
          role="tab"
          aria-selected={mode === m.id}
          title={m.hint}
          className={`gary-segmented-btn${mode === m.id ? " gary-segmented-btn--active" : ""}`}
          onClick={() => onModeChange(m.id)}
        >
          {m.label}
        </button>
      ))}
    </div>
  );

  if (mode === "plan") {
    return (
      <section className="gary-view" aria-label="Tasks">
        <header className="gary-view-toolbar gary-tasks-toolbar">
          <h2 className="gary-view-title">Tasks</h2>
          {switcher}
        </header>
        <PlanView
          snapshot={snapshot}
          onFetchStarterPrompt={onFetchStarterPrompt}
          onInspectTask={onInspectTask}
          onOpenMap={onOpenMap}
          onNotify={onNotify}
        />
      </section>
    );
  }

  return (
    <BoardView
      snapshot={snapshot}
      mode={mode === "dependencies" ? "dag" : "kanban"}
      switcher={switcher}
      onFetchStarterPrompt={onFetchStarterPrompt}
      onRethinkTask={onRethinkTask}
      onInspectTask={onInspectTask}
      focusedTaskId={focusedTaskId}
      onClearFocusedTask={onClearFocusedTask}
      onNotify={onNotify}
    />
  );
}
