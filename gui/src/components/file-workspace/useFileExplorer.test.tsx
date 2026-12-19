import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import useFileExplorer from "./useFileExplorer";

let resize: (width: number) => void;
vi.stubGlobal(
  "ResizeObserver",
  class {
    constructor(private callback: ResizeObserverCallback) {}
    observe() {
      resize = (width) =>
        act(() =>
          this.callback(
            [{ contentRect: { width } } as ResizeObserverEntry],
            this as unknown as ResizeObserver,
          ),
        );
    }
    disconnect() {}
  },
);
afterEach(() => vi.unstubAllGlobals());

function Explorer() {
  const state = useFileExplorer(true);
  return (
    <div ref={state.root}>
      <button onClick={() => state.setOpen(!state.open)}>Toggle</button>
      <button onClick={state.closeOverlay}>Select file</button>
      <output>{`${state.compact}:${state.open}:${state.preferred}`}</output>
    </div>
  );
}

it("overlays the tree in a narrow pane without replacing the wide-pane preference", () => {
  render(<Explorer />);
  resize(900);
  expect(screen.getByRole("status")).toHaveTextContent("false:true:true");
  // What a 1440 px window leaves beside the conversation.
  resize(840);
  expect(screen.getByRole("status")).toHaveTextContent("true:false:true");
  resize(900);
  resize(600);
  expect(screen.getByRole("status")).toHaveTextContent("true:false:true");
  fireEvent.click(screen.getByText("Toggle"));
  expect(screen.getByRole("status")).toHaveTextContent("true:true:true");
  fireEvent.click(screen.getByText("Select file"));
  expect(screen.getByRole("status")).toHaveTextContent("true:false:true");
  resize(900);
  expect(screen.getByRole("status")).toHaveTextContent("false:true:true");
  fireEvent.click(screen.getByText("Toggle"));
  resize(600);
  resize(900);
  expect(screen.getByRole("status")).toHaveTextContent("false:false:false");
});
