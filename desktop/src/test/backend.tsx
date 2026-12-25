import { render } from "@testing-library/react";
import { mockIPC } from "@tauri-apps/api/mocks";
import userEvent from "@testing-library/user-event";
import { App } from "../App";
import { createMockSnapshot } from "../hooks/useGary";
import type { DesktopSnapshot, UpdateCheckDto } from "../types/gary";

export type Args = Record<string, unknown>;
export type Handler = (args: Args) => unknown;

/** A promise the test settles by hand, for asserting on in-flight states. */
export function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

export function makeSnapshot(overrides: Partial<DesktopSnapshot> = {}): DesktopSnapshot {
  return { ...createMockSnapshot(), project_name: "demo", ...overrides };
}

export function makeUpdate(overrides: Partial<UpdateCheckDto> = {}): UpdateCheckDto {
  return {
    current_version: "1.4.0",
    latest_version: "1.5.0",
    latest_tag: "v1.5.0",
    update_available: true,
    release_url: "https://github.com/jasyohuang/gary/releases/tag/v1.5.0",
    release_notes: "Faster radar.",
    published_at: "2026-12-22T00:00:00Z",
    cli_asset_name: "gary-darwin-arm64.tar.gz",
    desktop_asset_name: "gary_1.5.0_aarch64.dmg",
    desktop_download_url:
      "https://github.com/jasyohuang/gary/releases/download/v1.5.0/gary_1.5.0_aarch64.dmg",
    auto_update_available: true,
    auto_update_reason: null,
    ...overrides,
  };
}

export const upToDate = makeUpdate({ latest_version: "1.4.0", update_available: false });

/**
 * Renders the whole app against a fake Tauri backend. Commands without a
 * handler reject, so a test fails if the app calls something it did not expect.
 * Rust commands return `Result<_, String>`: reject with plain strings.
 */
export function renderApp(handlers: Record<string, Handler> = {}) {
  const calls: Array<{ cmd: string; args: Args }> = [];
  const all: Record<string, Handler> = {
    get_snapshot: () => makeSnapshot(),
    check_for_updates: () => upToDate,
    ...handlers,
  };
  mockIPC(
    (cmd, args) => {
      calls.push({ cmd, args: (args ?? {}) as Args });
      const handler = all[cmd];
      if (!handler) return Promise.reject(`unexpected command: ${cmd}`);
      return handler((args ?? {}) as Args);
    },
    { shouldMockEvents: true },
  );
  return {
    user: userEvent.setup(),
    callsTo: (cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args),
    ...render(<App />),
  };
}
