import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { createStreamStore } from "../../hooks/workspace/streamStore";
import JumpToLatest from "./JumpToLatest";

it("marks new messages and streamed text that arrive after it appears", () => {
  const stream = createStreamStore();
  const onJump = vi.fn();
  const page = render(
    <JumpToLatest stream={stream} total={4} onJump={onJump} />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Jump to latest" }));
  expect(onJump).toHaveBeenCalledOnce();
  expect(document.querySelector(".workspace-latest-dot")).toBeNull();
  page.rerender(<JumpToLatest stream={stream} total={5} onJump={onJump} />);
  expect(
    screen.getByRole("button", { name: "Jump to latest (new text)" }),
  ).toBeInTheDocument();
  expect(document.querySelector(".workspace-latest-dot")).not.toBeNull();

  // A fresh button starts quiet again; streamed text marks it.
  page.unmount();
  render(<JumpToLatest stream={stream} total={5} onJump={onJump} />);
  expect(screen.getByRole("button", { name: "Jump to latest" })).toBeVisible();
  act(() => stream.set("New words"));
  expect(
    screen.getByRole("button", { name: "Jump to latest (new text)" }),
  ).toBeInTheDocument();
});
