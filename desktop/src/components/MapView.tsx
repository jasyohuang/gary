import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { DesktopSnapshot, ProjectMapDto } from "../types/gary";
import { renderBlueprintMarkdown } from "./blueprintMarkdown";
import "./MapView.css";

export interface MapViewProps {
  snapshot: DesktopSnapshot;
  theme: "dark" | "light";
  onFetchMap: () => Promise<ProjectMapDto>;
  onNotify?: (message: string) => void;
}

/**
 * Hosts the grand map page (assets/map/map.html) in a sandboxed frame, so the
 * app and `gary map` draw the same picture. They talk through `gary-map:*`
 * messages.
 */
export function MapView({ snapshot, theme, onFetchMap, onNotify }: MapViewProps) {
  const [data, setData] = useState<ProjectMapDto | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [mode, setMode] = useState<"map" | "document">("map");
  const [frameReady, setFrameReady] = useState(false);
  const frameRef = useRef<HTMLIFrameElement | null>(null);
  const requestRef = useRef(0);

  const refresh = useCallback(async () => {
    const request = ++requestRef.current;
    try {
      const next = await onFetchMap();
      if (request !== requestRef.current) return;
      setData(next);
      setError(null);
    } catch (err) {
      if (request !== requestRef.current) return;
      setError(err instanceof Error ? err.message : String(err));
    }
  }, [onFetchMap]);

  // New snapshots bring task progress. Edits to docs/GRAND_MAP.md don't create
  // one, so also refresh when the person comes back to the window.
  useEffect(() => {
    void refresh();
  }, [refresh, snapshot.generated_at]);
  useEffect(() => {
    const onFocus = () => void refresh();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [refresh]);
  useEffect(() => {
    return () => {
      requestRef.current = -1;
    };
  }, []);

  useEffect(() => {
    function onMessage(event: MessageEvent) {
      if (!frameRef.current || event.source !== frameRef.current.contentWindow) return;
      switch (event.data?.type) {
        case "gary-map:ready":
          setFrameReady(true);
          break;
        case "gary-map:key":
          // Keys pressed inside the frame never reach the app on their own.
          window.dispatchEvent(new KeyboardEvent("keydown", event.data.init));
          break;
        case "gary-map:copy":
          navigator.clipboard.writeText(String(event.data.text)).then(
            () => onNotify?.("Copied. Paste it to your AI assistant."),
            () => onNotify?.("Could not copy. In a terminal, run: gary map --prompt"),
          );
          break;
      }
    }
    window.addEventListener("message", onMessage);
    return () => window.removeEventListener("message", onMessage);
  }, [onNotify]);

  useEffect(() => {
    if (!frameReady || !data) return;
    // The sandboxed frame has no origin of its own to name here.
    frameRef.current?.contentWindow?.postMessage(
      { type: "gary-map:show", map: data.map, theme },
      "*",
    );
  }, [frameReady, data, theme]);

  const hasDocument = Boolean(snapshot.blueprint_content);
  const showDocument = hasDocument && mode === "document";
  const documentNodes = useMemo(
    () => (showDocument ? renderBlueprintMarkdown(snapshot.blueprint_content ?? "") : null),
    [showDocument, snapshot.blueprint_content],
  );

  return (
    <div className="gary-map">
      {hasDocument ? (
        <div className="gary-map-switch" role="group" aria-label="What to show">
          <button type="button" aria-pressed={!showDocument} onClick={() => setMode("map")}>
            Map
          </button>
          <button type="button" aria-pressed={showDocument} onClick={() => setMode("document")}>
            Blueprint document
          </button>
        </div>
      ) : null}

      {error ? (
        <div className="gary-map-error" role="alert">
          <p>The map could not be drawn. {error}</p>
          <button type="button" className="gary-btn gary-btn--sm" onClick={() => void refresh()}>
            Try again
          </button>
        </div>
      ) : null}

      {showDocument ? (
        <article className="gary-map-document" aria-label={snapshot.blueprint_path ?? "Blueprint"}>
          <div>{documentNodes}</div>
        </article>
      ) : null}

      {data ? (
        <iframe
          ref={frameRef}
          className="gary-map-frame"
          title="Grand map"
          sandbox="allow-scripts"
          srcDoc={data.page}
          hidden={showDocument}
        />
      ) : error ? null : (
        <p className="gary-map-loading" role="status">
          Drawing the map…
        </p>
      )}
    </div>
  );
}
