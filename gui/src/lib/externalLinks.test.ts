import { beforeEach, expect, it, vi } from "vitest";
import { openExternal } from "./externalLinks";

const mocks = vi.hoisted(() => ({ open: vi.fn() }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: mocks.open }));

beforeEach(() => {
  mocks.open.mockReset();
});

it("answers with nothing when the address opened", async () => {
  mocks.open.mockResolvedValue(undefined);
  await expect(openExternal("https://example.org")).resolves.toBeNull();
  expect(mocks.open).toHaveBeenCalledWith("https://example.org");
});

it("answers with what was thrown when the address was refused", async () => {
  mocks.open.mockRejectedValue("not allowed");
  await expect(openExternal("https://example.org")).resolves.toEqual({
    cause: "not allowed",
  });
});
