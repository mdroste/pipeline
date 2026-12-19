import { act, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import Elapsed from "./Elapsed";

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(new Date(100_000));
});
afterEach(() => vi.useRealTimers());

it("ticks while visible, pauses while hidden and catches up when shown", () => {
  let visibility: DocumentVisibilityState = "visible";
  const state = vi
    .spyOn(document, "visibilityState", "get")
    .mockImplementation(() => visibility);
  try {
    const view = render(
      <p>
        <Elapsed start={95_000} running />
      </p>,
    );
    expect(screen.getByText("5s")).toBeInTheDocument();
    act(() => void vi.advanceTimersByTime(2_000));
    expect(screen.getByText("7s")).toBeInTheDocument();
    visibility = "hidden";
    act(() => void document.dispatchEvent(new Event("visibilitychange")));
    act(() => void vi.advanceTimersByTime(10_000));
    expect(screen.getByText("7s")).toBeInTheDocument();
    expect(vi.getTimerCount()).toBe(0);
    visibility = "visible";
    act(() => void document.dispatchEvent(new Event("visibilitychange")));
    expect(screen.getByText("17s")).toBeInTheDocument();
    view.unmount();
    expect(vi.getTimerCount()).toBe(0);
  } finally {
    state.mockRestore();
  }
});

it("keeps every clock on screen in step and stops a finished one", () => {
  render(
    <>
      <p data-testid="run">
        <Elapsed start={40_000} running />
      </p>
      <p data-testid="pass">
        <Elapsed start={90_000} running />
      </p>
      <p data-testid="done">
        <Elapsed start={60_000} end={90_000} running />
      </p>
    </>,
  );
  act(() => void vi.advanceTimersByTime(1_500));
  expect(screen.getByTestId("run")).toHaveTextContent("1m 1s");
  expect(screen.getByTestId("pass")).toHaveTextContent("11s");
  expect(screen.getByTestId("done")).toHaveTextContent("30s");
  expect(vi.getTimerCount()).toBe(1);
});
