import { renderHook, act, waitFor } from "@testing-library/react";
import { beforeEach, it, expect, vi } from "vitest";
import { useSettingsDraft } from "./useSettingsDraft";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("./useProviderCatalogs", () => ({
  useProviderCatalogs: () => ({
    initialize: () => undefined,
    didSave: () => undefined,
  }),
}));

beforeEach(() => invoke.mockReset());

it("drops a save error once the failed edit is undone", async () => {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "get_settings")
      return Promise.resolve({
        settings: { local_base_url: "http://localhost:11434/v1" },
        warnings: [],
        undecryptable_keys: [],
      });
    if (cmd === "save_settings")
      return Promise.reject(new Error("Remote servers must use TLS"));
    return Promise.resolve();
  });
  const { result } = renderHook(() => useSettingsDraft());
  await waitFor(() => expect(result.current.loading).toBe(false));
  const original = result.current.settings!;
  act(() =>
    result.current.setSettings({
      ...original,
      local_base_url: "http://192.168.1.20:11434/v1",
    }),
  );
  await waitFor(() =>
    expect(result.current.saveError).toBe("Remote servers must use TLS"),
  );
  act(() => result.current.setSettings({ ...original }));
  expect(result.current.dirty).toBe(false);
  expect(result.current.saveError).toBeNull();
});

it("keeps the stored-key diagnostics after an unrelated save", async () => {
  const warning = "Could not decrypt OpenAI API key: Decryption failed.";
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "get_settings")
      return Promise.resolve({
        settings: { max_workers: 4 },
        warnings: [warning],
        undecryptable_keys: ["openai"],
      });
    return Promise.resolve();
  });
  const { result } = renderHook(() => useSettingsDraft());
  await waitFor(() => expect(result.current.loading).toBe(false));
  act(() =>
    result.current.setSettings({ ...result.current.settings!, max_workers: 8 }),
  );
  await waitFor(() => expect(result.current.dirty).toBe(false));
  await waitFor(() =>
    expect(
      invoke.mock.calls.filter(([cmd]) => cmd === "get_settings"),
    ).toHaveLength(2),
  );
  expect(result.current.undecryptableKeys).toEqual(["openai"]);
  expect(result.current.warnings).toEqual([warning]);
  // The reread diagnostics leave the saved draft alone.
  expect(result.current.settings?.max_workers).toBe(8);
});

it("asks for a dependency check only when a save can change readiness", async () => {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "get_settings")
      return Promise.resolve({
        settings: {
          max_workers: 4,
          paddle_page_retries: 1,
          preferred_provider: "claude",
        },
        warnings: [],
        undecryptable_keys: [],
      });
    return Promise.resolve();
  });
  const onSystemChange = vi.fn();
  const { result } = renderHook(() => useSettingsDraft(onSystemChange));
  await waitFor(() => expect(result.current.loading).toBe(false));
  const save = async (patch: Record<string, unknown>) => {
    act(() =>
      result.current.setSettings({ ...result.current.settings!, ...patch }),
    );
    await waitFor(() => expect(result.current.dirty).toBe(false));
  };
  await save({ max_workers: 8 });
  await save({ paddle_page_retries: 2 });
  await save({ preferred_provider: "codex" });
  expect(onSystemChange.mock.calls).toEqual([
    [{ readiness: false }],
    [{ readiness: false }],
    [{ readiness: true }],
  ]);
});

it("does not restore a key removed in another view when changing workers", async () => {
  let key = "";
  const marker = "__PIPELINE_STORED_SECRET__";
  const writes: string[] = [];
  invoke.mockImplementation(async (cmd: string, args) => {
    if (cmd === "get_settings")
      return {
        settings: { max_workers: 4, openai_api_key: key ? marker : "" },
        warnings: [],
        undecryptable_keys: [],
      };
    if (cmd === "save_settings") {
      const field = args.settings.openai_api_key;
      if (field !== undefined && field !== marker) key = field;
      writes.push(field);
    }
  });
  const a = renderHook(() => useSettingsDraft()).result;
  await waitFor(() => expect(a.current.loading).toBe(false));
  act(() =>
    a.current.setSettings({
      ...a.current.settings!,
      openai_api_key: "synthetic",
    }),
  );
  await waitFor(() => expect(writes.length).toBe(1), { timeout: 3000 });
  expect(key).toBe("synthetic");
  const b = renderHook(() => useSettingsDraft()).result;
  await waitFor(() =>
    expect(b.current.settings?.openai_api_key).toEqual(marker),
  );
  act(() =>
    b.current.setSettings({ ...b.current.settings!, openai_api_key: "" }),
  );
  await waitFor(() => expect(writes.length).toBe(2), { timeout: 3000 });
  expect(key).toBe("");
  act(() => a.current.setSettings({ ...a.current.settings!, max_workers: 8 }));
  await waitFor(() => expect(writes.length).toBe(3), { timeout: 3000 });
  expect(writes).toEqual(["synthetic", "", undefined]);
  expect(key).toBe("");
});
