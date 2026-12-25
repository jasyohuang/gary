import { act, screen, waitFor, within } from "@testing-library/react";
import { emit } from "@tauri-apps/api/event";
import { describe, expect, it } from "vitest";
import { deferred, makeUpdate, renderApp, upToDate, type Handler } from "./test/backend";
import type { UpdateProgressDto } from "./types/gary";

const pill = () => screen.findByRole("button", { name: /^Update available: v1\.5\.0/ });
const updateDialog = () => screen.findByRole("dialog", { name: "G.A.R.Y. Release Updates" });

async function openUpdateDialog(handlers: Record<string, Handler> = {}) {
  const app = renderApp({ check_for_updates: () => makeUpdate(), ...handlers });
  await app.user.click(await pill());
  return { ...app, dialog: within(await updateDialog()) };
}

function progress(overrides: Partial<UpdateProgressDto>) {
  return act(() =>
    emit("gary://update-progress", {
      stage: "downloading",
      message: "Downloading signed update…",
      downloaded_bytes: 0,
      total_bytes: null,
      percent: null,
      ...overrides,
    }),
  );
}

describe("checking for updates", () => {
  it("checks once on launch and stays quiet when up to date", async () => {
    const { callsTo } = renderApp();
    await screen.findByText(/Connected · Live/);
    expect(callsTo("check_for_updates")).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /Update available/ })).toBeNull();
  });

  it("does not disturb the app when the launch check fails", async () => {
    const check = deferred<never>();
    renderApp({ check_for_updates: () => check.promise });
    await screen.findByText(/Connected · Live/);
    await act(async () => check.reject("GitHub is unreachable"));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText(/GitHub is unreachable/)).toBeNull();
  });

  it("shows why a manual check failed", async () => {
    let attempts = 0;
    const { user } = renderApp({
      check_for_updates: () =>
        ++attempts === 1 ? upToDate : Promise.reject("GitHub rate limit exceeded"),
    });
    await user.click(await screen.findByRole("button", { name: /Command Palette/ }));
    await user.type(screen.getByLabelText("Filter commands"), "check for updates{Enter}");
    const dialog = within(await updateDialog());
    expect(dialog.getByRole("alert").textContent).toBe("GitHub rate limit exceeded");
  });
});

describe("one-click desktop update", () => {
  it("shows both versions and installs with the CLI by default", async () => {
    const { user, dialog, callsTo } = await openUpdateDialog({
      install_desktop_update: () => new Promise(() => {}),
    });
    expect(dialog.getByText("Installed v1.4.0")).toBeTruthy();
    expect(dialog.getByText("Latest v1.5.0")).toBeTruthy();
    expect(callsTo("install_desktop_update")).toEqual([]);

    await user.click(dialog.getByRole("button", { name: "Update & Restart (v1.5.0)" }));
    expect(callsTo("install_desktop_update")).toEqual([{ include_cli: true }]);
  });

  it("leaves the CLI alone when that box is unticked", async () => {
    const { user, dialog, callsTo } = await openUpdateDialog({
      install_desktop_update: () => new Promise(() => {}),
    });
    await user.click(dialog.getByRole("checkbox"));
    await user.click(dialog.getByRole("button", { name: /^Update & Restart/ }));
    expect(callsTo("install_desktop_update")).toEqual([{ include_cli: false }]);
  });

  it("follows download progress and blocks a second install or closing", async () => {
    const { user, dialog, callsTo } = await openUpdateDialog({
      install_desktop_update: () => new Promise(() => {}),
    });
    await user.click(dialog.getByRole("button", { name: /^Update & Restart/ }));
    expect(dialog.getByRole("status").textContent).toContain("Verifying signed update manifest");

    await progress({ message: "Downloading signed update… 5.0 / 10.0 MB", percent: 50 });
    expect(dialog.getByRole("status").textContent).toBe(
      "Downloading signed update… 5.0 / 10.0 MB50%",
    );

    await user.click(dialog.getByRole("button", { name: "Updating & Restarting…" }));
    await user.click(dialog.getByRole("button", { name: "Close update dialog" }));
    await user.click(dialog.getByRole("button", { name: "Close" }));
    expect(callsTo("install_desktop_update")).toHaveLength(1);
    expect(await updateDialog()).toBeTruthy();
  });

  it("reports a failed install and allows another try", async () => {
    const { user, dialog, callsTo } = await openUpdateDialog({
      install_desktop_update: () =>
        Promise.reject("failed to install signed desktop update: signature mismatch"),
    });
    await user.click(dialog.getByRole("button", { name: /^Update & Restart/ }));
    expect((await dialog.findByRole("alert")).textContent).toContain("signature mismatch");
    expect(dialog.queryByRole("status")).toBeNull();

    await user.click(dialog.getByRole("button", { name: /^Update & Restart/ }));
    await waitFor(() => expect(callsTo("install_desktop_update")).toHaveLength(2));
  });

  // Known bug: App's global Escape handler skips the "installing" guard.
  it.fails("keeps the dialog open when Escape is pressed mid-install", async () => {
    const { user, dialog } = await openUpdateDialog({
      install_desktop_update: () => new Promise(() => {}),
    });
    await user.click(dialog.getByRole("button", { name: /^Update & Restart/ }));
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog", { name: "G.A.R.Y. Release Updates" })).not.toBeNull();
  });

  // Known bug: the update button only renders once a workspace has loaded, so
  // a release that breaks loading also hides the way to the release that fixes it.
  it.fails("still offers the update when the workspace cannot load", async () => {
    const { callsTo } = renderApp({
      get_snapshot: () => Promise.reject("database schema is newer than this app"),
      check_for_updates: () => makeUpdate(),
    });
    await screen.findByText("No workspace snapshot loaded yet.");
    await waitFor(() => expect(callsTo("check_for_updates")).toHaveLength(1));
    expect(screen.queryByText(/1\.5\.0/)).not.toBeNull();
  });
});

describe("without a signed package for this platform", () => {
  const manual = makeUpdate({
    auto_update_available: false,
    auto_update_reason: "No signed auto-update package found for this platform.",
  });

  it("explains why and offers the installer instead", async () => {
    const { user, dialog, callsTo } = await openUpdateDialog({
      check_for_updates: () => manual,
      open_external_url: () => null,
    });
    expect(dialog.getByRole("note").textContent).toBe(manual.auto_update_reason);
    expect(dialog.queryByRole("button", { name: /Update & Restart/ })).toBeNull();

    await user.click(dialog.getByRole("button", { name: "Download gary_1.5.0_aarch64.dmg" }));
    expect(callsTo("open_external_url")).toEqual([{ url: manual.desktop_download_url }]);
  });

  it("falls back to the release page when there is no installer either", async () => {
    const { user, dialog, callsTo } = await openUpdateDialog({
      check_for_updates: () => ({
        ...manual,
        desktop_asset_name: null,
        desktop_download_url: null,
      }),
      open_external_url: () => null,
    });
    await user.click(dialog.getByRole("button", { name: "Download Desktop Installer" }));
    expect(callsTo("open_external_url")).toEqual([{ url: manual.release_url }]);
  });

  it("updates the CLI and shows what happened", async () => {
    const { user, dialog } = await openUpdateDialog({
      check_for_updates: () => manual,
      update_gary_cli: () => ({
        previous_version: "1.4.0",
        new_version: "1.5.0",
        installed_path: "/home/me/.local/bin/gary",
        sha256_verified: true,
        already_up_to_date: false,
        skills_refreshed: false,
        note: "Binary updated, but `gary setup` failed.",
      }),
    });
    await user.click(dialog.getByRole("button", { name: /CLI & Skills/ }));
    const status = (await dialog.findByRole("status")).textContent;
    expect(status).toContain("v1.4.0 → v1.5.0");
    expect(status).toContain("SHA-256 verified");
    expect(status).not.toContain("Skills refreshed");
    expect(status).toContain("`gary setup` failed");
  });

  it("shows why a CLI update failed", async () => {
    const { user, dialog } = await openUpdateDialog({
      check_for_updates: () => manual,
      update_gary_cli: () => Promise.reject("checksum mismatch"),
    });
    await user.click(dialog.getByRole("button", { name: /CLI & Skills/ }));
    expect((await dialog.findByRole("alert")).textContent).toBe("checksum mismatch");
  });
});
