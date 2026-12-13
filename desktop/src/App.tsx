import type { DesktopSnapshot } from "./types/gary";

export function App() {
  const placeholder: Pick<DesktopSnapshot, "project_name" | "store_mode"> = {
    project_name: "G.A.R.Y.",
    store_mode: "global",
  };

  return (
    <main style={{ fontFamily: "system-ui, sans-serif", padding: "2rem" }}>
      <h1>{placeholder.project_name} Desktop Cockpit</h1>
      <p>Tauri v2 shell initialized ({placeholder.store_mode} store mode).</p>
    </main>
  );
}

export default App;
