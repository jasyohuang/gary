/**
 * Checks things TypeScript and Rust cannot check for each other: the IPC
 * boundary, and the version numbers the self-updater compares.
 */
import { describe, expect, it } from "vitest";
import pkg from "../package.json";
import lock from "../package-lock.json";
import tauriConf from "../src-tauri/tauri.conf.json";
import hookSource from "./hooks/useGary.ts?raw";
import tsTypes from "./types/gary.ts?raw";
import desktopCargo from "../src-tauri/Cargo.toml?raw";
import commandsSource from "../src-tauri/src/commands.rs?raw";
import libSource from "../src-tauri/src/lib.rs?raw";
import rustTypes from "../src-tauri/src/types.rs?raw";
import rootCargo from "../../Cargo.toml?raw";

const names = (source: string, pattern: RegExp) =>
  [...source.matchAll(pattern)].map((m) => m[1]).sort();

/** Field names per struct/interface, for flat `{ name: type }` bodies. */
function fields(source: string, block: RegExp, field: RegExp) {
  return Object.fromEntries(
    [...source.matchAll(block)].map(([, name, body]) => [name, names(body, field)]),
  );
}

describe("frontend and backend agree", () => {
  it("on which commands exist", () => {
    const registered = names(libSource, /commands::(\w+)/g);
    const invoked = names(hookSource, /invoke(?:<[^(]*>)?\(\s*"(\w+)"/g);
    expect(invoked.length).toBeGreaterThan(15);
    expect(invoked.filter((cmd) => !registered.includes(cmd))).toEqual([]);
  });

  it("on snake_case arguments for every command", () => {
    const attributes = commandsSource.match(/#\[tauri::command.*\]/g) ?? [];
    expect(attributes).toHaveLength(names(libSource, /commands::(\w+)/g).length);
    expect(new Set(attributes)).toEqual(
      new Set(['#[tauri::command(rename_all = "snake_case")]']),
    );
  });

  it("on the fields of every shared type", () => {
    const rust = fields(rustTypes, /pub struct (\w+) \{([^}]*)\}/g, /^\s*pub (\w+):/gm);
    const ts = fields(tsTypes, /export interface (\w+) \{([^}]*)\}/g, /^\s*(\w+)\??:/gm);
    expect(Object.keys(rust).length).toBeGreaterThan(20);
    expect(ts).toEqual(rust);
  });
});

describe("release version", () => {
  const cargoVersion = (toml: string) => /^version = "([^"]+)"/m.exec(toml)?.[1];

  // The updater compares the published version with tauri.conf.json. If a
  // release ships with an older number there, installed apps offer the same
  // update again after every restart.
  it("is the same everywhere it is written down", () => {
    expect({
      "package.json": pkg.version,
      "package-lock.json": lock.version,
      "Cargo.toml": cargoVersion(rootCargo),
      "desktop/src-tauri/Cargo.toml": cargoVersion(desktopCargo),
    }).toEqual({
      "package.json": tauriConf.version,
      "package-lock.json": tauriConf.version,
      "Cargo.toml": tauriConf.version,
      "desktop/src-tauri/Cargo.toml": tauriConf.version,
    });
  });

  // VITE_RELEASE_TAG is set by .github/workflows/release.yml.
  const tag: string | undefined = import.meta.env.VITE_RELEASE_TAG;
  it.skipIf(!tag)("matches the tag being released", () => {
    expect(tag).toBe(`v${tauriConf.version}`);
  });
});
