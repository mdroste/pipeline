import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import FindBar from "./FindBar";

const act = {
  onQuery: vi.fn(),
  onNext: vi.fn(),
  onPrevious: vi.fn(),
  onClose: vi.fn(),
};
beforeEach(() => vi.clearAllMocks());
afterEach(cleanup);

const bar = (props: Partial<Parameters<typeof FindBar>[0]> = {}) => (
  <FindBar
    label="Find in report"
    query="wage"
    found={{ current: 3, total: 12 }}
    {...act}
    {...props}
  />
);
const input = () => screen.getByRole("textbox", { name: "Find in report" });

it("takes focus and reports what is typed", () => {
  render(bar());
  expect(input()).toHaveFocus();
  fireEvent.change(input(), { target: { value: "wages" } });
  expect(act.onQuery).toHaveBeenCalledWith("wages");
});

it("moves with Enter and Shift+Enter, and closes with Escape", () => {
  const outside = vi.fn();
  render(<div onKeyDown={outside}>{bar()}</div>);
  fireEvent.keyDown(input(), { key: "Enter" });
  expect(act.onNext).toHaveBeenCalledOnce();
  fireEvent.keyDown(input(), { key: "Enter", shiftKey: true });
  expect(act.onPrevious).toHaveBeenCalledOnce();
  outside.mockClear();
  fireEvent.keyDown(input(), { key: "Escape" });
  expect(act.onClose).toHaveBeenCalledOnce();
  // Escape must not also close the page or panel around the bar.
  expect(outside).not.toHaveBeenCalled();
});

it("leaves keys alone while an input method is composing", () => {
  render(bar());
  fireEvent.keyDown(input(), { key: "Enter", isComposing: true });
  fireEvent.keyDown(input(), { key: "Escape", isComposing: true });
  expect(act.onNext).not.toHaveBeenCalled();
  expect(act.onClose).not.toHaveBeenCalled();
});

it("says where the reader is, and turns the arrows off with no match", () => {
  const { rerender } = render(bar());
  const status = screen.getByRole("status");
  expect(status).toHaveTextContent("3 of 12");
  rerender(bar({ found: { current: 3, total: 20, more: true } }));
  expect(status).toHaveTextContent("3 of 20+");
  rerender(bar({ busy: true }));
  expect(status).toHaveTextContent("Finding…");
  rerender(bar({ found: { current: 0, total: 0 } }));
  expect(status).toHaveTextContent("No matches.");
  for (const name of ["Previous match", "Next match"])
    expect(screen.getByRole("button", { name })).toBeDisabled();
  rerender(bar({ found: null }));
  expect(status).toBeEmptyDOMElement();
});

it("offers Find only for a search that waits to be asked", () => {
  const onFind = vi.fn();
  const { rerender } = render(bar());
  expect(screen.queryByRole("button", { name: "Find" })).toBeNull();
  rerender(bar({ onFind, found: null }));
  fireEvent.click(screen.getByRole("button", { name: "Find" }));
  fireEvent.keyDown(input(), { key: "Enter" });
  expect(onFind).toHaveBeenCalledTimes(2);
  expect(act.onNext).not.toHaveBeenCalled();
  rerender(bar({ onFind, query: " ", found: null }));
  expect(screen.getByRole("button", { name: "Find" })).toBeDisabled();
});
