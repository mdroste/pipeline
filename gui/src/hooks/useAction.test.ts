import { act, renderHook } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import useAction from "./useAction";

it("is busy until the work ends, and keeps why it failed until the next", async () => {
  const { result } = renderHook(() => useAction());
  let fail!: (cause: unknown) => void;
  act(() => {
    void result.current.run(() => new Promise((_, reject) => (fail = reject)));
  });
  expect(result.current.busy).toBe(true);
  await act(async () => fail(new Error("Already stopped.")));
  expect(result.current).toMatchObject({
    busy: false,
    error: "Already stopped.",
  });
  await act(() => result.current.run(async () => {}));
  expect(result.current).toMatchObject({ busy: false, error: "" });
});

it("hands a failure to the screen that shows it", async () => {
  const onError = vi.fn();
  const { result } = renderHook(() => useAction(onError));
  await act(() => result.current.run(() => Promise.reject(new Error("No."))));
  expect(onError).toHaveBeenCalledExactlyOnceWith("No.");
  expect(result.current).toMatchObject({ busy: false, error: "" });
});
