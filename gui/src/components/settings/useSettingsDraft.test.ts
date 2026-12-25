import { renderHook, act, waitFor } from "@testing-library/react";
import { it, expect, vi } from "vitest";
import { appEvents } from "../../lib/appEvents";
import { useSettingsDraft } from "./useSettingsDraft";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("./useProviderCatalogs", () => ({
  useProviderCatalogs: () => ({
    initialize: () => undefined,
    didSave: () => undefined,
  }),
}));

it("offers to discard a stored key that no longer decrypts and reloads afterwards", async () => {
  let undecryptable = ["google"];
  invoke.mockImplementation((cmd: string, args?: Record<string, unknown>) => {
    if (cmd === "get_settings")
      return Promise.resolve({
        settings: { active_profile: "auto-review" },
        warnings: undecryptable.length
          ? ["Could not decrypt Google API key: Decryption failed."]
          : [],
        undecryptable_keys: undecryptable,
      });
    if (cmd === "discard_undecryptable_secret") {
      expect(args).toEqual({ provider: "google" });
      undecryptable = [];
      return Promise.resolve();
    }
    return Promise.reject(new Error(`unexpected ${cmd}`));
  });
  const { result } = renderHook(() => useSettingsDraft());
  await waitFor(() => expect(result.current.loading).toBe(false));
  expect(result.current.undecryptableKeys).toEqual(["google"]);
  await act(async () => {
    await result.current.discardStoredKey("google");
  });
  expect(invoke).toHaveBeenCalledWith("discard_undecryptable_secret", {
    provider: "google",
  });
  expect(result.current.undecryptableKeys).toEqual([]);
  expect(result.current.warnings).toEqual([]);
});

it("takes a Claude plan answer saved elsewhere without writing it back", async () => {
  invoke.mockReset();
  const saved: unknown[] = [];
  invoke.mockImplementation((cmd: string, args?: { settings?: unknown }) => {
    if (cmd === "get_settings")
      return Promise.resolve({
        settings: { max_workers: 4, claude_plan_notice: 0 },
        warnings: [],
        undecryptable_keys: [],
      });
    if (cmd === "save_settings") saved.push(args?.settings);
    return Promise.resolve();
  });
  const { result } = renderHook(() => useSettingsDraft());
  await waitFor(() => expect(result.current.loading).toBe(false));

  // The Get started guide saved the answer while this page was open.
  act(() =>
    appEvents.emit("claude-plan-notice-changed", { claude_plan_notice: 1 }),
  );
  expect(result.current.settings?.claude_plan_notice).toBe(1);
  expect(result.current.dirty).toBe(false);

  // A later edit saves only itself, and never the stale earlier answer.
  act(() =>
    result.current.setSettings({ ...result.current.settings!, max_workers: 8 }),
  );
  await waitFor(() => expect(saved).toEqual([{ max_workers: 8 }]));
  expect(result.current.settings?.claude_plan_notice).toBe(1);
});

it("saves the same edit again after a failed save and a revert", async () => {
  invoke.mockReset();
  const saved: unknown[] = [];
  let failNext = true;
  invoke.mockImplementation((cmd: string, args?: { settings?: unknown }) => {
    if (cmd === "get_settings")
      return Promise.resolve({
        settings: { max_workers: 4 },
        warnings: [],
        undecryptable_keys: [],
      });
    if (cmd === "save_settings") {
      if (failNext) {
        failNext = false;
        return Promise.reject(new Error("Disk full"));
      }
      saved.push(args?.settings);
    }
    return Promise.resolve();
  });
  const { result } = renderHook(() => useSettingsDraft());
  await waitFor(() => expect(result.current.loading).toBe(false));
  const original = result.current.settings!;
  const edited = { ...original, max_workers: 8 };

  act(() => result.current.setSettings(edited));
  await waitFor(() => expect(result.current.saveError).toBe("Disk full"));
  // A failed save keeps the edit on screen and unsaved.
  expect(result.current.settings).toEqual(edited);
  expect(result.current.dirty).toBe(true);

  act(() => result.current.setSettings({ ...original }));
  expect(result.current.dirty).toBe(false);
  act(() => result.current.setSettings({ ...edited }));

  await waitFor(() => expect(saved).toEqual([{ max_workers: 8 }]));
  await waitFor(() => expect(result.current.dirty).toBe(false));
  expect(result.current.saveError).toBeNull();
});

it("keeps retrying a newer edit that follows a failed save", async () => {
  invoke.mockReset();
  const saved: unknown[] = [];
  let failNext = true;
  invoke.mockImplementation((cmd: string, args?: { settings?: unknown }) => {
    if (cmd === "get_settings")
      return Promise.resolve({
        settings: { max_workers: 4 },
        warnings: [],
        undecryptable_keys: [],
      });
    if (cmd === "save_settings") {
      if (failNext) {
        failNext = false;
        return Promise.reject(new Error("Disk full"));
      }
      saved.push(args?.settings);
    }
    return Promise.resolve();
  });
  const { result } = renderHook(() => useSettingsDraft());
  await waitFor(() => expect(result.current.loading).toBe(false));
  const original = result.current.settings!;
  act(() => result.current.setSettings({ ...original, max_workers: 8 }));
  await waitFor(() => expect(result.current.saveError).toBe("Disk full"));
  act(() => result.current.setSettings({ ...original, max_workers: 9 }));
  await waitFor(() => expect(saved).toEqual([{ max_workers: 9 }]));
  await waitFor(() => expect(result.current.dirty).toBe(false));
});

it("follows the default Pipeline works out, without saving it", async () => {
  let provider = "claude";
  const saves: unknown[] = [];
  invoke.mockReset();
  invoke.mockImplementation((cmd: string, args?: { settings: unknown }) => {
    if (cmd === "get_settings")
      return Promise.resolve({
        settings: { preferred_provider: provider, max_retries: 1 },
        warnings: [],
        undecryptable_keys: [],
      });
    if (cmd === "save_settings") saves.push(args?.settings);
    return Promise.resolve();
  });
  const { result, unmount } = renderHook(() => useSettingsDraft());
  await waitFor(() => expect(result.current.loading).toBe(false));

  // Signing in to ChatGPT moves the default. An edit in progress stays.
  provider = "codex";
  act(() =>
    result.current.setSettings({ ...result.current.settings!, max_retries: 3 }),
  );
  await act(() => result.current.followDefault());
  expect(result.current.settings).toMatchObject({
    preferred_provider: "codex",
    max_retries: 3,
  });
  await waitFor(() => expect(saves).toEqual([{ max_retries: 3 }]));
  await waitFor(() => expect(result.current.dirty).toBe(false));

  // A chosen default doesn't move.
  act(() =>
    result.current.setSettings({
      ...result.current.settings!,
      preferred_provider: "local",
      default_model_chosen: true,
    }),
  );
  await act(() => result.current.followDefault());
  expect(result.current.settings?.preferred_provider).toBe("local");
  unmount();
});
