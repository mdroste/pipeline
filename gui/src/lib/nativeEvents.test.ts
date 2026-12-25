import { beforeEach, expect, it, vi } from "vitest";
import { subscribeNative } from "./nativeEvents";

const mocks = vi.hoisted(() => ({ listen: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: mocks.listen }));

beforeEach(() => {
  mocks.listen.mockReset();
});

it("stops a subscription that resolves after the stop", async () => {
  const unlisten = vi.fn();
  let register!: (stop: () => void) => void;
  mocks.listen.mockReturnValue(
    new Promise((resolve) => {
      register = resolve;
    }),
  );
  subscribeNative("tasks:changed", vi.fn())();
  expect(unlisten).not.toHaveBeenCalled();
  register(unlisten);
  await vi.waitFor(() => expect(unlisten).toHaveBeenCalledOnce());
});

it("stops a subscription at once when it has resolved, and only once", async () => {
  const unlisten = vi.fn();
  const registered = Promise.resolve(unlisten);
  mocks.listen.mockReturnValue(registered);
  const stop = subscribeNative("tasks:changed", vi.fn());
  await registered;
  stop();
  stop();
  expect(unlisten).toHaveBeenCalledOnce();
});

it("shows nothing when the registration is refused", async () => {
  const refused = Promise.reject(new Error("refused"));
  mocks.listen.mockReturnValue(refused);
  const stop = subscribeNative("tasks:changed", vi.fn());
  await refused.catch(() => undefined);
  expect(stop).not.toThrow();
});
