import { act, renderHook, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import type { Settings } from "../../lib/settingsTypes";
import { useProviderCatalogs } from "./useProviderCatalogs";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

it("loads models again when a connection setting goes back to its saved value", async () => {
  invoke.mockImplementation(
    async (_cmd: string, args: { provider: string; settings: Settings }) => ({
      provider: args.provider,
      transport: "api",
      source: "live",
      source_version: "",
      fetched_at: "now",
      stale: false,
      models: [],
      roles: [],
    }),
  );
  const saved = {
    claude_access_mode: "subscription",
    codex_access_mode: "subscription",
    antigravity_access_mode: "subscription",
    anthropic_api_key: "",
    openai_api_key: "",
    google_api_key: "",
    local_api_key: "",
    local_base_url: "http://localhost:11434/v1",
  } as Settings;
  const { result, rerender } = renderHook(
    ({ settings }) => useProviderCatalogs(settings),
    { initialProps: { settings: null as Settings | null } },
  );
  act(() => result.current.initialize(saved));
  rerender({ settings: saved });
  await waitFor(() => expect(result.current.catalogBlocked.local).toBe(false));
  const localLoads = () =>
    invoke.mock.calls.filter(([, args]) => args.provider === "local").length;
  const before = localLoads();

  // An edit that is never saved, for example one the backend rejects.
  rerender({
    settings: { ...saved, local_base_url: "http://192.168.1.20:11434/v1" },
  });
  expect(result.current.catalogBlocked.local).toBe(true);
  expect(localLoads()).toBe(before);

  rerender({ settings: { ...saved } });
  await waitFor(() => expect(result.current.catalogBlocked.local).toBe(false));
  expect(localLoads()).toBe(before + 1);
});
