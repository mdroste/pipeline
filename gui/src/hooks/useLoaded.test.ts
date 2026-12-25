import { act, renderHook } from "@testing-library/react";
import { expect, it } from "vitest";
import useLoaded from "./useLoaded";

/** A read whose answers arrive when the test says so. */
function reads() {
  const waiting: Record<
    string,
    { resolve: (value: string) => void; reject: (cause: unknown) => void }[]
  > = {};
  const mount = (key: string | null) =>
    renderHook(
      ({ key }) =>
        useLoaded(
          key,
          () =>
            new Promise<string>((resolve, reject) =>
              (waiting[key!] ??= []).push({ resolve, reject }),
            ),
        ),
      { initialProps: { key } },
    );
  return { waiting, mount };
}

it("loads for its key and says what went wrong", async () => {
  const { waiting, mount } = reads();
  const { result, rerender } = mount("a");
  expect(result.current).toEqual({ value: null, error: "", loading: true });
  await act(async () => waiting.a[0].resolve("A"));
  expect(result.current).toEqual({ value: "A", error: "", loading: false });
  rerender({ key: "b" });
  expect(result.current).toEqual({ value: null, error: "", loading: true });
  await act(async () => waiting.b[0].reject(new Error("No folder.")));
  expect(result.current).toEqual({
    value: null,
    error: "No folder.",
    loading: false,
  });
});

it("drops an answer for a key it has left", async () => {
  const { waiting, mount } = reads();
  const { result, rerender } = mount("a");
  rerender({ key: "b" });
  await act(async () => waiting.b[0].resolve("B"));
  await act(async () => waiting.a[0].resolve("A"));
  expect(result.current.value).toBe("B");
  // The first answer belongs to the earlier visit.
  rerender({ key: "a" });
  expect(result.current).toEqual({ value: null, error: "", loading: true });
  await act(async () => waiting.a[1].resolve("A again"));
  expect(result.current.value).toBe("A again");
});

it("loads nothing without a key", () => {
  const { waiting, mount } = reads();
  const { result, rerender } = mount(null);
  expect(result.current).toEqual({ value: null, error: "", loading: false });
  rerender({ key: "a" });
  rerender({ key: null });
  expect(result.current.loading).toBe(false);
  expect(waiting.a).toHaveLength(1);
});
