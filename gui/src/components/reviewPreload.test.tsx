import { act, fireEvent, render, screen } from "@testing-library/react";
import { Suspense } from "react";
import { expect, it, vi } from "vitest";
import { preloadable } from "../lib/preloadable";

function Form() {
  return <input aria-label="Review note" />;
}

it("renders a preloaded review form on the first render", async () => {
  const load = vi.fn(async () => ({ default: Form }));
  const { Component, preload } = preloadable(load);
  await Promise.all([preload(), preload()]);
  render(
    <Suspense fallback="Opening">
      <Component />
    </Suspense>,
  );
  expect(screen.getByRole("textbox")).toBeVisible();
  expect(load).toHaveBeenCalledTimes(1);
});

it("keeps a cold-opened form mounted when its parent rerenders", async () => {
  let resolve!: (module: { default: typeof Form }) => void;
  const { Component } = preloadable(
    () =>
      new Promise<{ default: typeof Form }>((done) => {
        resolve = done;
      }),
  );
  const view = () => (
    <Suspense fallback="Opening">
      <Component />
    </Suspense>
  );
  const { rerender } = render(view());
  expect(screen.getByText("Opening")).toBeVisible();
  await act(async () => resolve({ default: Form }));
  fireEvent.change(screen.getByRole("textbox"), {
    target: { value: "My note" },
  });
  rerender(view());
  expect(screen.getByRole("textbox")).toHaveValue("My note");
});

it("retries navigation after a speculative load failed", async () => {
  const load = vi
    .fn()
    .mockRejectedValueOnce(new Error("Unavailable"))
    .mockResolvedValue({ default: Form });
  const { Component, preload } = preloadable(load);
  await preload();
  render(
    <Suspense fallback="Opening">
      <Component />
    </Suspense>,
  );
  expect(await screen.findByRole("textbox")).toBeVisible();
  expect(load).toHaveBeenCalledTimes(2);
});
