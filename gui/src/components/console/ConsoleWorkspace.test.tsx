import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import Console from "../Console";
import ConsoleWorkspace from "./ConsoleWorkspace";
import useConsoleSize from "./useConsoleSize";
import { EMPTY_USAGE } from "../../lib/runViews";

class TestPointerEvent extends MouseEvent {
  pointerId: number;
  isPrimary: boolean;
  constructor(type: string, init: PointerEventInit = {}) {
    super(type, init);
    this.pointerId = init.pointerId ?? 1;
    this.isPrimary = init.isPrimary ?? true;
  }
}
let width = 1200;
beforeEach(() => {
  width = 1200;
  localStorage.clear();
  vi.stubGlobal("PointerEvent", TestPointerEvent);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(
    () => new DOMRect(0, 0, width, 800),
  );
});
afterEach(async () => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  await new Promise((r) => setTimeout(r));
});
function setup() {
  return render(
    <ConsoleWorkspace
      console={
        <Console
          logs={[
            { line: "hello", session: 1, label: "Review", level: "info", t: 1 },
          ]}
          usage={EMPTY_USAGE}
        />
      }
    >
      <textarea
        style={{ flexGrow: 1 }}
        aria-label="Document"
        defaultValue="kept"
      />
    </ConsoleWorkspace>,
  );
}
it("docks through keyboard controls without remounting the reader or document", () => {
  setup();
  const panel = screen.getByTestId("console-panel");
  const doc = screen.getByRole("textbox", { name: "Document" });
  fireEvent.change(doc, { target: { value: "unsaved" } });
  fireEvent.click(screen.getByRole("button", { name: "View" }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Left" }));
  expect(panel).toHaveAttribute("data-position", "left");
  expect(screen.getByRole("textbox", { name: "Document" })).toBe(doc);
  expect(doc).toHaveValue("unsaved");
  expect(localStorage.getItem("pipeline.review.console.position")).toBe("left");
  const size = screen.getByRole("separator", { name: "Resize activity log" });
  expect(size).toHaveAttribute("aria-orientation", "vertical");
  const start = Number(size.getAttribute("aria-valuenow"));
  fireEvent.keyDown(size, { key: "ArrowRight" });
  expect(Number(size.getAttribute("aria-valuenow"))).toBe(start + 8);
});
it("previews and drops at the right edge and cancels on Escape", () => {
  setup();
  const handle = screen.getByRole("button", {
    name: "Drag the activity log to dock it",
  });
  fireEvent.pointerDown(handle, { button: 0, clientX: 100, clientY: 700 });
  fireEvent.pointerMove(document, { clientX: 1100, clientY: 200 });
  expect(screen.getByRole("status")).toHaveTextContent(
    "Dock the activity log on the right",
  );
  fireEvent.pointerUp(document, { clientX: 1100, clientY: 200 });
  expect(screen.getByTestId("console-panel")).toHaveAttribute(
    "data-position",
    "right",
  );
  fireEvent.pointerDown(handle, { button: 0, clientX: 1100, clientY: 200 });
  fireEvent.pointerMove(document, { clientX: 50, clientY: 200 });
  fireEvent.keyDown(document, { key: "Escape" });
  expect(screen.queryByRole("status")).not.toBeInTheDocument();
  expect(screen.getByTestId("console-panel")).toHaveAttribute(
    "data-position",
    "right",
  );
  expect(document.body.style.cursor).toBe("");
});
it("ignores an outside drop and cleans up when unmounted mid-drag", () => {
  const { unmount } = setup();
  const handle = screen.getByRole("button", {
    name: "Drag the activity log to dock it",
  });
  fireEvent.pointerDown(handle, { button: 0, clientX: 100, clientY: 700 });
  fireEvent.pointerMove(document, { clientX: 50, clientY: 200 });
  fireEvent.pointerUp(document, { clientX: -10, clientY: 200 });
  expect(screen.getByTestId("console-panel")).toHaveAttribute(
    "data-position",
    "bottom",
  );
  fireEvent.pointerDown(handle, { button: 0, clientX: 100, clientY: 700 });
  fireEvent.pointerMove(document, { clientX: 50, clientY: 200 });
  unmount();
  expect(document.body.style.cursor).toBe("");
});
it("uses the bottom on narrow windows while retaining side preference", () => {
  width = 640;
  localStorage.setItem("pipeline.review.console.position", "right");
  setup();
  expect(screen.getByTestId("console-panel")).toHaveAttribute(
    "data-position",
    "bottom",
  );
  fireEvent.click(screen.getByRole("button", { name: "View" }));
  expect(screen.getByRole("menuitemradio", { name: "Right" })).toHaveAttribute(
    "aria-checked",
    "true",
  );
});
it("collapses to a bottom bar and restores the side on expansion", () => {
  localStorage.setItem("pipeline.review.console.position", "left");
  setup();
  fireEvent.click(screen.getByRole("button", { name: /Activity log/ }));
  expect(screen.getByTestId("console-panel")).toHaveAttribute(
    "data-position",
    "bottom",
  );
  fireEvent.click(screen.getByRole("button", { name: /Activity log/ }));
  expect(screen.getByTestId("console-panel")).toHaveAttribute(
    "data-position",
    "left",
  );
});

it("keeps a collapsed console consistently collapsed when its dock preference is dragged", () => {
  setup();
  fireEvent.click(screen.getByRole("button", { name: /Activity log/ }));
  const handle = screen.getByRole("button", {
    name: "Drag the activity log to dock it",
  });
  fireEvent.pointerDown(handle, { button: 0, clientX: 100, clientY: 700 });
  fireEvent.pointerMove(document, { clientX: 1100, clientY: 200 });
  fireEvent.pointerUp(document, { clientX: 1100, clientY: 200 });
  expect(screen.getByTestId("console-panel")).toHaveAttribute(
    "data-position",
    "bottom",
  );
  expect(screen.queryByRole("separator")).not.toBeInTheDocument();
  expect(localStorage.getItem("pipeline.review.console.position")).toBe(
    "right",
  );
});

it("resets review layout without replacing unsaved content or other preferences", () => {
  localStorage.setItem("pipeline.review.console.position", "right");
  localStorage.setItem("pipeline.review.console.height", "400");
  localStorage.setItem("pipeline.review.console.width", "600");
  localStorage.setItem("pipeline.ui.navRailMode", "expanded");
  setup();
  const doc = screen.getByRole("textbox", { name: "Document" });
  fireEvent.change(doc, { target: { value: "unsaved work" } });
  fireEvent.click(screen.getByRole("button", { name: "View" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Reset layout" }));
  expect(doc).toHaveValue("unsaved work");
  expect(screen.getByTestId("console-panel")).toHaveAttribute(
    "data-position",
    "bottom",
  );
  expect(localStorage.getItem("pipeline.review.console.height")).toBe("240");
  expect(localStorage.getItem("pipeline.review.console.width")).toBe("440");
  expect(localStorage.getItem("pipeline.ui.navRailMode")).toBe("expanded");
});

function SizeProbe() {
  const { size, resize } = useConsoleSize(true);
  return (
    <button type="button" onClick={() => resize(400)}>
      Console size {size}
    </button>
  );
}

it("keeps a size chosen after a reset when the console mounts again", () => {
  const view = (key: string) => (
    <ConsoleWorkspace
      console={
        <>
          <Console key={key} logs={[]} usage={EMPTY_USAGE} />
          <SizeProbe key={`probe-${key}`} />
        </>
      }
    >
      <div />
    </ConsoleWorkspace>
  );
  const { rerender } = render(view("run-a"));
  fireEvent.click(screen.getByRole("button", { name: "View" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Reset layout" }));
  fireEvent.click(screen.getByRole("button", { name: "Console size 240" }));
  expect(
    screen.getByRole("button", { name: "Console size 400" }),
  ).toBeVisible();
  rerender(view("run-b"));
  expect(
    screen.getByRole("button", { name: "Console size 400" }),
  ).toBeVisible();
});
