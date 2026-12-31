import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
const last = <T,>(values: T[]) => values[values.length - 1];
const mocks = vi.hoisted(() => ({
  getDocument: vi.fn(),
  open: vi.fn(),
  destroy: vi.fn(),
  events: [] as Array<{ name: string; value: unknown }>,
  options: [] as unknown[],
  viewers: [] as Array<{
    setDocument: ReturnType<typeof vi.fn>;
    cleanup: ReturnType<typeof vi.fn>;
    scroll: ReturnType<typeof vi.fn>;
  }>,
  links: [] as Array<{ setDocument: ReturnType<typeof vi.fn> }>,
}));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: mocks.open }));
vi.mock("pdfjs-dist/legacy/build/pdf.mjs", () => ({
  GlobalWorkerOptions: {},
  getDocument: mocks.getDocument,
  PDFDataRangeTransport: class {
    constructor(
      public length: number,
      public initialData: unknown,
    ) {}
    onDataRange = vi.fn();
  },
}));
vi.mock("pdfjs-dist/legacy/web/pdf_viewer.mjs", () => {
  class Bus {
    listeners = new Map<string, Array<(v: unknown) => void>>();
    on(name: string, fn: (v: unknown) => void) {
      this.listeners.set(name, [...(this.listeners.get(name) ?? []), fn]);
    }
    dispatch(name: string, value: unknown) {
      mocks.events.push({ name, value });
      for (const fn of this.listeners.get(name) ?? []) fn(value);
    }
  }
  class Viewer {
    scaleValue = "page-width";
    scaleAssignments: string[] = [];
    get currentScaleValue() {
      return this.scaleValue;
    }
    set currentScaleValue(value: string) {
      this.scaleValue = value;
      this.scaleAssignments.push(value);
    }
    pagesRotation = 0;
    pagesCount = 2;
    currentScale = 1;
    page = 1;
    bus: Bus;
    get eventBus() {
      return this.bus;
    }
    pdfDocument: unknown;
    viewer: HTMLElement;
    scroll = vi.fn();
    constructor(options: {
      eventBus: Bus;
      viewer: HTMLElement;
      container: HTMLElement;
      abortSignal: AbortSignal;
    }) {
      mocks.options.push(options);
      this.bus = options.eventBus;
      this.viewer = options.viewer;
      mocks.viewers.push(this);
      options.container.addEventListener("scroll", this.scroll, {
        signal: options.abortSignal,
      });
    }
    get currentPageNumber() {
      return this.page;
    }
    set currentPageNumber(n: number) {
      // PDF.js rejects fractional page numbers the same way.
      if (!Number.isInteger(n)) throw new Error("Invalid page number.");
      this.page = n;
      this.bus.dispatch("pagechanging", {});
    }
    setDocument = vi.fn((document: unknown) => {
      this.pdfDocument = document;
      if (document === null) {
        this.viewer.replaceChildren();
        return;
      }
      this.viewer.innerHTML =
        '<div class="page" data-page-number="1"><span>Selected words</span></div>';
      this.bus.dispatch("pagesinit", {});
    });
    cleanup = vi.fn();
    getPageView() {
      return {
        viewport: {
          width: 100,
          height: 200,
          viewBox: [0, 0, 100, 200],
          convertToPdfPoint: (x: number, y: number) => [x, 200 - y],
          convertToViewportPoint: (x: number, y: number) => [x, 200 - y],
        },
      };
    }
  }
  return {
    EventBus: Bus,
    PDFViewer: Viewer,
    PDFLinkService: class {
      constructor() {
        mocks.links.push(this);
      }
      setViewer() {}
      setDocument = vi.fn();
      goToDestination() {
        return Promise.resolve();
      }
    },
    PDFFindController: class {},
  };
});
import { reviewClient } from "../../lib/passageReview";
import PdfReader from "./PdfReader";
import { decodePdf } from "./pdfDocument";
beforeEach(() => {
  vi.clearAllMocks();
  mocks.open.mockResolvedValue(undefined);
  mocks.events = [];
  mocks.options = [];
  mocks.viewers = [];
  mocks.links = [];
  mocks.destroy.mockResolvedValue(undefined);
  localStorage.clear();
  mocks.getDocument.mockReturnValue({
    promise: Promise.resolve(pdfDocument(2, ["i", "1"])),
    destroy: mocks.destroy,
  });
});
function pdfDocument(numPages: number, labels: string[] | null = null) {
  return {
    numPages,
    getPageLabels: async () => labels,
    getOutline: async () => [
      { title: "Introduction", dest: "intro", items: [] },
    ],
    getPage: () => new Promise(() => {}),
  };
}
type ViewerProbe = {
  page: number;
  scaleValue: string;
  scaleAssignments: string[];
};
it("reveals tools on demand and restores focus after closing search", async () => {
  const { container } = render(
    <PdfReader
      documentKey="tools"
      title="Paper"
      load={async () => "JVBERg=="}
      onSelection={vi.fn()}
    />,
  );
  await screen.findByText("of 2");
  expect(screen.queryByLabelText("Find in PDF")).not.toBeInTheDocument();
  expect(screen.queryByText("Rotate clockwise")).not.toBeInTheDocument();
  fireEvent.keyDown(container.querySelector(".pdf-scroll-container")!, {
    key: "f",
    ctrlKey: true,
  });
  await waitFor(() =>
    expect(screen.getByLabelText("Find in PDF")).toHaveFocus(),
  );
  fireEvent.change(screen.getByLabelText("Find in PDF"), {
    target: { value: "Euler" },
  });
  fireEvent.keyDown(screen.getByLabelText("Find in PDF"), {
    key: "Enter",
    shiftKey: true,
  });
  expect(last(mocks.events)).toMatchObject({
    name: "find",
    value: { query: "Euler", findPrevious: true, type: "again" },
  });
  const bus = (
    last(mocks.options) as {
      eventBus: { dispatch: (name: string, value: unknown) => void };
    }
  ).eventBus;
  act(() =>
    bus.dispatch("updatefindmatchescount", {
      matchesCount: { current: 1, total: 3 },
    }),
  );
  expect(screen.getByText("1 of 3")).toBeVisible();
  act(() =>
    bus.dispatch("updatefindcontrolstate", {
      matchesCount: { current: 2, total: 3 },
    }),
  );
  expect(screen.getByText("2 of 3")).toBeVisible();
  fireEvent.keyDown(screen.getByLabelText("Find in PDF"), { key: "Escape" });
  expect(screen.queryByLabelText("Find in PDF")).not.toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Find" })).toHaveFocus();
  expect(last(mocks.events)).toMatchObject({ name: "findbarclose" });
  fireEvent.click(screen.getByRole("button", { name: "More actions" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /Select region/ }));
  expect(container.querySelector(".pdf-scroll-container")).toHaveClass(
    "pdf-region-mode",
  );
  expect(screen.queryByRole("menu")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Done" }));
  expect(container.querySelector(".pdf-scroll-container")).not.toHaveClass(
    "pdf-region-mode",
  );
  fireEvent.click(screen.getByRole("button", { name: /^Zoom:/ }));
  fireEvent.click(screen.getByRole("menuitemradio", { name: "Fit page" }));
  expect(viewer().scaleValue).toBe("page-fit");
  fireEvent.click(
    screen.getByRole("button", { name: "Thumbnails and outline" }),
  );
  fireEvent.click(screen.getByRole("radio", { name: "Outline" }));
  expect(screen.getByRole("button", { name: "Introduction" })).toBeVisible();
});

it("hands sidebar and comparison previews to the same live viewer", async () => {
  const preview = {
    pageNumber: 1,
    getViewport: () => ({ width: 80, height: 120 }),
    render: () => ({ promise: Promise.resolve(), cancel: vi.fn() }),
  };
  const pdf = { ...pdfDocument(1), getPage: async () => preview };
  mocks.getDocument.mockReturnValue({
    promise: Promise.resolve(pdf),
    destroy: mocks.destroy,
  });
  const opened = vi.fn();
  const { unmount } = render(
    <PdfReader
      documentKey="thumb"
      title="Paper"
      load={async () => "JVBERg=="}
      onDocument={opened}
    />,
  );
  await screen.findByText("of 1");
  const reader = opened.mock.calls[0][0];
  const rendered = () =>
    mocks.events.filter((event) => event.name === "thumbnailrendered");
  fireEvent.click(
    screen.getByRole("button", { name: "Thumbnails and outline" }),
  );
  await waitFor(() => expect(rendered()).toHaveLength(1));
  expect(rendered()[0].value).toMatchObject({
    pdfPage: preview,
    pageNumber: 1,
  });
  reader.thumbnailRendered(preview);
  expect(rendered()).toHaveLength(2);
  unmount();
  reader.thumbnailRendered(preview);
  expect(rendered()).toHaveLength(2);
});

it("windows thumbnails while scrolling and follows page jumps in long documents", async () => {
  mocks.getDocument.mockReturnValue({
    promise: Promise.resolve(pdfDocument(500)),
    destroy: mocks.destroy,
  });
  render(
    <PdfReader
      documentKey="very-long"
      title="Paper"
      load={async () => "JVBERg=="}
    />,
  );
  await screen.findByText("of 500");
  fireEvent.click(
    screen.getByRole("button", { name: "Thumbnails and outline" }),
  );
  const thumbnails = screen.getByLabelText("Page thumbnails");
  expect(
    screen.getAllByRole("button", { name: /^Open page/ }).length,
  ).toBeLessThan(15);
  fireEvent.scroll(thumbnails, { target: { scrollTop: 100 * 176 } });
  expect(
    screen.getByRole("button", { name: "Open page 101" }),
  ).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Open page 1" }),
  ).not.toBeInTheDocument();
  expect(
    screen.getAllByRole("button", { name: /^Open page/ }).length,
  ).toBeLessThan(15);
  fireEvent.click(screen.getByRole("button", { name: "Open page 101" }));
  expect(viewer().page).toBe(101);
  expect(screen.getByRole("button", { name: "Open page 101" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  const input = screen.getByLabelText("PDF page number");
  fireEvent.change(input, { target: { value: "450" } });
  fireEvent.keyDown(input, { key: "Enter" });
  expect(screen.getByRole("button", { name: "Open page 450" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  expect(thumbnails.scrollTop).toBeGreaterThan(400 * 176);
  fireEvent.keyDown(thumbnails, { key: "End" });
  expect(viewer().page).toBe(500);
  expect(screen.getByRole("button", { name: "Open page 500" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  fireEvent.keyDown(thumbnails, { key: "Home" });
  expect(viewer().page).toBe(1);
  expect(screen.getByRole("button", { name: "Open page 1" })).toHaveAttribute(
    "aria-current",
    "page",
  );
});
const viewer = () => last(mocks.viewers) as unknown as ViewerProbe;
it("loads only supplied bytes with text and annotation layers, and routes external links", async () => {
  const { container, unmount } = render(
    <PdfReader
      documentKey="pdf"
      title="Paper"
      load={async () => "JVBERi0xLjQ="}
    />,
  );
  await screen.findByText("of 2");
  expect(mocks.getDocument).toHaveBeenCalledWith(
    expect.objectContaining({
      data: expect.any(Uint8Array),
      cMapUrl: "/pdf-assets/cmaps/",
    }),
  );
  expect(mocks.options[0]).toMatchObject({
    imageResourcesPath: "/pdf-assets/images/",
    textLayerMode: 1,
    annotationMode: 1,
  });
  fireEvent.click(screen.getByLabelText("Next PDF page"));
  expect(screen.getByLabelText("PDF page number")).toHaveValue("1");
  fireEvent.click(screen.getByRole("button", { name: "Find" }));
  fireEvent.change(screen.getByLabelText("Find in PDF"), {
    target: { value: "Euler" },
  });
  fireEvent.click(
    within(screen.getByRole("search")).getByRole("button", { name: "Find" }),
  );
  expect(mocks.events).toContainEqual({
    name: "find",
    value: expect.objectContaining({ query: "Euler", highlightAll: true }),
  });
  const link = document.createElement("a");
  link.href = "https://example.org/paper";
  link.textContent = "Reference";
  container.querySelector(".pdfViewer")!.append(link);
  fireEvent.click(link);
  expect(mocks.open).toHaveBeenCalledWith("https://example.org/paper");
  link.href = "file:///etc/passwd";
  fireEvent.click(link);
  expect(mocks.open).toHaveBeenCalledTimes(1);
  unmount();
  expect(mocks.destroy).toHaveBeenCalled();
});
it("offers the existing page-image fallback when PDF bytes cannot load", async () => {
  render(
    <PdfReader
      documentKey="missing"
      title="Paper"
      load={async () => {
        throw new Error("Missing captured PDF");
      }}
      fallback={<div>Retained page image</div>}
    />,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Missing captured PDF",
  );
  fireEvent.click(screen.getByRole("button", { name: "Use page images" }));
  expect(screen.getByText("Retained page image")).toBeVisible();
});

it("shows the backend’s message when a captured PDF can’t be opened", async () => {
  // workbench_file_open rejects with a structured WorkbenchError, not an Error.
  const read = vi.fn().mockRejectedValue({
    kind: "notFound",
    message: "This checkpoint was removed.",
    recovery: "Open the current version instead.",
  });
  render(
    <PdfReader
      title="Paper"
      documentKey="pruned"
      capture={{ id: "paper", read, release: vi.fn() }}
    />,
  );
  const alert = await screen.findByRole("alert");
  expect(alert).toHaveTextContent(
    "This checkpoint was removed. Open the current version instead.",
  );
  expect(alert).not.toHaveTextContent("[object Object]");
});

it("aborts replaced viewers, clears document references, and detaches scroll listeners", async () => {
  const load = async () => "JVBERg==";
  const { rerender, container, unmount } = render(
    <PdfReader documentKey="first" title="Paper" load={load} />,
  );
  await screen.findByText("of 2");
  const scrollContainer = container.querySelector(".pdfViewer")!.parentElement!;
  for (const key of ["second", "third"]) {
    const previous = last(mocks.viewers)!;
    const previousLinks = last(mocks.links)!;
    const signal = (last(mocks.options) as { abortSignal: AbortSignal })
      .abortSignal;
    expect(signal.aborted).toBe(false);
    fireEvent.scroll(scrollContainer);
    const calls = previous.scroll.mock.calls.length;
    rerender(<PdfReader documentKey={key} title="Paper" load={load} />);
    await waitFor(() => expect(last(mocks.viewers)).not.toBe(previous));
    await screen.findByText("of 2");
    expect(signal.aborted).toBe(true);
    expect(previous.setDocument).toHaveBeenLastCalledWith(null);
    expect(previousLinks.setDocument).toHaveBeenLastCalledWith(null);
    expect(previous.cleanup).toHaveBeenCalledOnce();
    fireEvent.scroll(scrollContainer);
    expect(previous.scroll).toHaveBeenCalledTimes(calls);
    expect(last(mocks.viewers)!.scroll).toHaveBeenCalledOnce();
  }
  mocks.destroy.mockRejectedValueOnce(new Error("Worker already stopped"));
  unmount();
  await act(async () => {});
  for (const options of mocks.options)
    expect((options as { abortSignal: AbortSignal }).abortSignal.aborted).toBe(
      true,
    );
  expect(last(mocks.viewers)!.setDocument).toHaveBeenLastCalledWith(null);
  expect(last(mocks.links)!.setDocument).toHaveBeenLastCalledWith(null);
  expect(mocks.destroy).toHaveBeenCalledTimes(3);
});

it("cleans up failed viewers on retry and when switching to fallback", async () => {
  mocks.getDocument.mockReturnValue({
    promise: Promise.reject(new Error("Invalid PDF")),
    destroy: mocks.destroy,
  });
  render(
    <PdfReader
      documentKey="broken"
      title="Paper"
      load={async () => "JVBERg=="}
      fallback={<div>Fallback pages</div>}
    />,
  );
  await screen.findByRole("alert");
  mocks.getDocument.mockReturnValue({
    promise: Promise.reject(new Error("Still invalid")),
    destroy: mocks.destroy,
  });
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() => expect(mocks.options).toHaveLength(2));
  expect(
    (mocks.options[0] as { abortSignal: AbortSignal }).abortSignal.aborted,
  ).toBe(true);
  await screen.findByText(/Still invalid/);
  fireEvent.click(screen.getByRole("button", { name: "Use page images" }));
  expect(screen.getByText("Fallback pages")).toBeVisible();
  expect(
    (mocks.options[1] as { abortSignal: AbortSignal }).abortSignal.aborted,
  ).toBe(true);
  expect(
    mocks.links.every(
      (link) => last(link.setDocument.mock.calls)?.[0] === null,
    ),
  ).toBe(true);
  expect(mocks.destroy).toHaveBeenCalledTimes(2);
});
it("attaches selected text with its page and normalized PDF region", async () => {
  const selected = vi.fn();
  const { container } = render(
    <PdfReader
      documentKey="selection"
      title="Paper"
      load={async () => "JVBERg=="}
      onSelection={selected}
    />,
  );
  await screen.findByText("Selected words");
  const page = container.querySelector<HTMLElement>(".page")!;
  page.getBoundingClientRect = () => new DOMRect(0, 0, 100, 200);
  const range = document.createRange();
  range.selectNodeContents(page.querySelector("span")!);
  range.getBoundingClientRect = () => new DOMRect(10, 20, 20, 20);
  window.getSelection()!.removeAllRanges();
  window.getSelection()!.addRange(range);
  await act(async () => fireEvent.pointerUp(page));
  await waitFor(() =>
    expect(selected).toHaveBeenCalledWith({
      page: 1,
      quote: "Selected words",
      region: [0.1, 0.1, 0.2, 0.1],
    }),
  );
  expect(page.querySelector(".pdf-research-selection")).toBeNull();
});

it.each([
  ["Add note…", "Note or revision guidance"],
  ["Suggest a revision…", "Proposed replacement"],
  ["Find source…", "Pipeline has no captured build"],
])("opens %s directly from selected PDF text", async (action, field) => {
  const list = vi.spyOn(reviewClient, "list").mockResolvedValue([]);
  const build = vi.spyOn(reviewClient, "build").mockResolvedValue(null);
  try {
    const { container, rerender } = render(
      <PdfReader
        documentKey="review"
        title="Paper"
        reviewScope={{ workspaceId: "ws" }}
        reviewHash={"a".repeat(64)}
        load={async () => "JVBERg=="}
      />,
    );
    const span = await screen.findByText("Selected words");
    const page = span.closest(".page")!;
    page.getBoundingClientRect = () => new DOMRect(0, 0, 100, 200);
    const range = document.createRange();
    range.selectNodeContents(span);
    range.getBoundingClientRect = () => new DOMRect(10, 20, 60, 32);
    range.getClientRects = () =>
      [
        new DOMRect(10, 20, 60, 14),
        new DOMRect(10, 38, 15, 14),
      ] as unknown as DOMRectList;
    const selected = window.getSelection()!;
    selected.removeAllRanges();
    selected.addRange(range);
    fireEvent.pointerUp(span);
    // The captured-document reader echoes the selected annotation back as a highlight.
    rerender(
      <PdfReader
        documentKey="review"
        title="Paper"
        reviewScope={{ workspaceId: "ws" }}
        reviewHash={"a".repeat(64)}
        load={async () => "JVBERg=="}
        highlight={{
          page: 1,
          region: [0.1, 0.1, 0.6, 0.16],
          quote: "Selected words",
        }}
      />,
    );
    expect(
      page.querySelector(".pdf-research-selection,.pdf-passage-fragment"),
    ).toBeNull();
    fireEvent.contextMenu(span, { clientX: 18, clientY: 42 });
    expect(screen.getByRole("menuitem", { name: "Copy" })).toBeInTheDocument();
    selected.removeAllRanges();
    fireEvent.click(screen.getByRole("menuitem", { name: action }));
    if (action === "Find source…")
      await screen.findByText(/Pipeline has no captured build/);
    else expect(await screen.findByLabelText(field)).toBeInTheDocument();
    expect(screen.getAllByText("Selected words").length).toBeGreaterThan(1);
    expect(container.querySelector(".pdf-research-selection")).toBeNull();
  } finally {
    list.mockRestore();
    build.mockRestore();
  }
});
it("outlines an explicitly selected PDF region", async () => {
  const { container } = render(
    <PdfReader
      documentKey="region"
      title="Paper"
      load={async () => "JVBERg=="}
      highlight={{ page: 1, region: [0.1, 0.1, 0.6, 0.16], quote: "" }}
    />,
  );
  await screen.findByText("Selected words");
  await waitFor(() =>
    expect(
      container.querySelector(".pdf-research-selection"),
    ).toBeInTheDocument(),
  );
});
it("goes to a typed page only on Enter or blur, and ignores fractional pages", async () => {
  render(
    <PdfReader
      documentKey="typed"
      title="Paper"
      initialPage={1.5}
      load={async () => "JVBERg=="}
    />,
  );
  await screen.findByText("of 2");
  const box = screen.getByLabelText("PDF page number");
  await waitFor(() => expect(box).toHaveValue("1"));
  expect(viewer().page).toBe(2);
  fireEvent.change(box, { target: { value: "" } });
  expect(box).toHaveValue("");
  fireEvent.change(box, { target: { value: "2.5" } });
  fireEvent.keyDown(box, { key: "Enter" });
  expect(viewer().page).toBe(2);
  expect(box).toHaveValue("1");
  fireEvent.change(box, { target: { value: "i" } });
  expect(viewer().page).toBe(2);
  fireEvent.blur(box);
  expect(viewer().page).toBe(1);
  expect(box).toHaveValue("i");
  fireEvent.change(box, { target: { value: "2" } });
  fireEvent.keyDown(box, { key: "Enter" });
  expect(viewer().page).toBe(2);
});

it("returns to a linked page each time the same page link is followed", async () => {
  const load = async () => "JVBERg==";
  const { rerender } = render(
    <PdfReader
      documentKey="linked"
      title="Paper"
      reveal={{ page: 2 }}
      load={load}
    />,
  );
  await screen.findByText("of 2");
  await waitFor(() => expect(viewer().page).toBe(2));
  // The researcher scrolls back to page 1.
  viewer().page = 1;
  rerender(
    <PdfReader
      documentKey="linked"
      title="Paper"
      reveal={{ page: 2 }}
      load={load}
    />,
  );
  expect(viewer().page).toBe(2);
});

it("starts thumbnails and search afresh for a different document", async () => {
  mocks.getDocument.mockReturnValue({
    promise: Promise.resolve(pdfDocument(30)),
    destroy: mocks.destroy,
  });
  const load = async () => "JVBERg==";
  const { rerender } = render(
    <PdfReader documentKey="long" title="Paper" load={load} />,
  );
  await screen.findByText("of 30");
  fireEvent.click(
    screen.getByRole("button", { name: "Thumbnails and outline" }),
  );
  fireEvent.scroll(screen.getByLabelText("Page thumbnails"), {
    target: { scrollTop: 24 * 176 },
  });
  expect(screen.getByLabelText("Open page 25")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Find" }));
  fireEvent.change(screen.getByLabelText("Find in PDF"), {
    target: { value: "Euler" },
  });
  mocks.getDocument.mockReturnValue({
    promise: Promise.resolve(pdfDocument(5)),
    destroy: mocks.destroy,
  });
  rerender(<PdfReader documentKey="short" title="Paper" load={load} />);
  await screen.findByText("of 5");
  expect(screen.getByLabelText("Find in PDF")).toHaveValue("");
  expect(screen.getAllByLabelText(/^Open page/)).toHaveLength(5);
  expect(screen.getByLabelText("Page thumbnails").scrollTop).toBe(0);
  expect(
    screen.queryByRole("button", { name: "Next 12" }),
  ).not.toBeInTheDocument();
});

it("fits a reader opened in a hidden pane once it is shown, and refits on resize", async () => {
  let notify: ResizeObserverCallback | undefined;
  const disconnect = vi.fn();
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(callback: ResizeObserverCallback) {
        notify = callback;
      }
      observe() {}
      disconnect = disconnect;
    },
  );
  const resize = (width: number, height: number) =>
    act(async () => {
      notify!(
        [{ contentRect: { width, height } }] as ResizeObserverEntry[],
        {} as ResizeObserver,
      );
      await new Promise((resolve) => requestAnimationFrame(resolve));
    });
  try {
    const { unmount } = render(
      <PdfReader
        documentKey="hidden"
        title="Paper"
        load={async () => "JVBERg=="}
      />,
    );
    await screen.findByText("of 2");
    // The jsdom container has no width, like a reader in a hidden pane.
    expect(viewer().scaleAssignments).toEqual([]);
    await resize(0, 0);
    expect(viewer().scaleAssignments).toEqual([]);
    await resize(600, 800);
    expect(viewer().scaleAssignments).toEqual(["page-width"]);
    await resize(450, 800);
    expect(viewer().scaleAssignments).toEqual(["page-width", "page-width"]);
    viewer().scaleValue = "1.5";
    await resize(500, 800);
    expect(viewer().scaleAssignments).toHaveLength(2);
    unmount();
    expect(disconnect).toHaveBeenCalled();
  } finally {
    vi.unstubAllGlobals();
  }
});
it("keeps reading a touched file from its new stream without reopening it", async () => {
  const retired = "pipeline-file://localhost/old";
  const current = "pipeline-file://localhost/new";
  const fetchMock = vi.fn(async (url: string | URL | Request) =>
    String(url) === retired
      ? new Response(null, { status: 410 })
      : new Response(new Uint8Array([1, 2, 3, 4]), {
          status: 206,
          headers: { "content-range": "bytes 10-13/1000" },
        }),
  );
  vi.stubGlobal("fetch", fetchMock);
  const reader = (url: string) => (
    <PdfReader
      documentKey="touched"
      title="Paper"
      load={async () => ""}
      stream={{ url, size: 1000 }}
    />
  );
  try {
    const { rerender } = render(reader(retired));
    await screen.findByText("of 2");
    const opened = mocks.getDocument.mock.calls.length;
    const options = last(mocks.getDocument.mock.calls)[0] as {
      range: {
        requestDataRange: (begin: number, end: number) => void;
        onDataRange: ReturnType<typeof vi.fn>;
      };
    };
    rerender(reader(current));
    options.range.requestDataRange(10, 14);
    await waitFor(() => expect(options.range.onDataRange).toHaveBeenCalled());
    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock.mock.calls[0][0]).toBe(current);
    expect(mocks.getDocument).toHaveBeenCalledTimes(opened);
  } finally {
    vi.unstubAllGlobals();
  }
});

it("retries a range on the new stream when the URL changes mid-request", async () => {
  const retired = "pipeline-file://localhost/old";
  const current = "pipeline-file://localhost/new";
  let refuse: (response: Response) => void = () => {};
  const fetchMock = vi.fn((url: string | URL | Request) =>
    String(url) === retired
      ? new Promise<Response>((done) => (refuse = done))
      : Promise.resolve(
          new Response(new Uint8Array([1, 2, 3, 4]), { status: 206 }),
        ),
  );
  vi.stubGlobal("fetch", fetchMock);
  const reader = (url: string) => (
    <PdfReader
      documentKey="touched-mid-request"
      title="Paper"
      load={async () => ""}
      stream={{ url, size: 1000 }}
    />
  );
  try {
    const { rerender } = render(reader(retired));
    await screen.findByText("of 2");
    const options = last(mocks.getDocument.mock.calls)[0] as {
      range: {
        requestDataRange: (begin: number, end: number) => void;
        onDataRange: ReturnType<typeof vi.fn>;
      };
    };
    options.range.requestDataRange(10, 14);
    rerender(reader(current));
    refuse(new Response(null, { status: 410 }));
    await waitFor(() => expect(options.range.onDataRange).toHaveBeenCalled());
    expect(fetchMock.mock.calls[1][0]).toBe(current);
    expect(screen.queryByText(/could not be read/)).toBeNull();
  } finally {
    vi.unstubAllGlobals();
  }
});

it("reads a streamed PDF on demand instead of loading the whole file", async () => {
  const load = vi.fn(async () => "JVBERg==");
  const fetchMock = vi.fn(
    async () =>
      new Response(new Uint8Array([1, 2, 3, 4]), {
        status: 206,
        headers: { "content-range": "bytes 10-13/1000" },
      }),
  );
  vi.stubGlobal("fetch", fetchMock);
  try {
    render(
      <PdfReader
        documentKey="stream"
        title="Paper"
        load={load}
        stream={{ url: "pipeline-file://localhost/token", size: 1000 }}
      />,
    );
    await screen.findByText("of 2");
    expect(load).not.toHaveBeenCalled();
    const options = last(mocks.getDocument.mock.calls)[0] as {
      range: {
        length: number;
        requestDataRange: (begin: number, end: number) => void;
        onDataRange: ReturnType<typeof vi.fn>;
      };
      disableAutoFetch: boolean;
    };
    expect(options.range.length).toBe(1000);
    expect(options.disableAutoFetch).toBe(true);
    options.range.requestDataRange(10, 14);
    await waitFor(() =>
      expect(options.range.onDataRange).toHaveBeenCalledWith(
        10,
        new Uint8Array([1, 2, 3, 4]),
      ),
    );
    expect(fetchMock).toHaveBeenCalledWith(
      "pipeline-file://localhost/token",
      expect.objectContaining({ headers: { Range: "bytes=10-13" } }),
    );
  } finally {
    vi.unstubAllGlobals();
  }
});

it("renews an evicted captured PDF token against the same revision and releases both tokens", async () => {
  vi.stubGlobal("__TAURI_INTERNALS__", {
    convertFileSrc: (token: string) => token,
  });
  const file = {
    path: "doc.pdf",
    hash: "verified",
    bytes: 1000,
    text: null,
    base64: null,
    mime: "application/pdf",
    editable: false,
    truncated: false,
    externalPath: null,
    rangeCapture: true,
  };
  const read = vi
    .fn()
    .mockResolvedValueOnce({ ...file, streamToken: "old" })
    .mockResolvedValueOnce({ ...file, streamToken: "new" });
  const release = vi.fn();
  const fetchMock = vi.fn(async (url: string) =>
    url === "old"
      ? new Response(null, { status: 410 })
      : new Response(new Uint8Array([1, 2]), { status: 206 }),
  );
  vi.stubGlobal("fetch", fetchMock);
  try {
    const { unmount } = render(
      <PdfReader
        title="Paper"
        documentKey="captured"
        capture={{ id: "paper", read, release }}
      />,
    );
    await screen.findByText("of 2");
    expect(fetchMock).not.toHaveBeenCalled();
    const { range } = last(mocks.getDocument.mock.calls)[0];
    range.requestDataRange(20, 22);
    await waitFor(() =>
      expect(range.onDataRange).toHaveBeenCalledWith(
        20,
        new Uint8Array([1, 2]),
      ),
    );
    expect(release.mock.calls).toEqual([["old"]]);
    unmount();
    expect(release.mock.calls).toEqual([["old"], ["new"]]);
  } finally {
    vi.unstubAllGlobals();
  }
});

it("keeps the reading position when a rebuilt file reloads", async () => {
  mocks.getDocument.mockReturnValue({
    promise: Promise.resolve(pdfDocument(2)),
    destroy: mocks.destroy,
  });
  const load = async () => "JVBERg==";
  const viewer = () => last(mocks.viewers) as unknown as ViewerProbe;
  const { rerender } = render(
    <PdfReader
      documentKey="a:p:h1"
      positionKey="a:p"
      title="Paper"
      load={load}
    />,
  );
  await screen.findByText("of 2");
  act(() => {
    (viewer() as unknown as { currentPageNumber: number }).currentPageNumber =
      2;
  });
  expect(JSON.parse(localStorage.getItem("pipeline.pdf.a:p")!)).toMatchObject({
    page: 2,
  });

  rerender(
    <PdfReader
      documentKey="a:p:h2"
      positionKey="a:p"
      title="Paper"
      load={load}
    />,
  );
  await waitFor(() => expect(mocks.viewers).toHaveLength(2));
  await waitFor(() => expect(viewer().page).toBe(2));
  expect(screen.getByLabelText("PDF page number")).toHaveValue("2");
  expect(localStorage.getItem("pipeline.pdf.a:p:h1")).toBeNull();
  expect(localStorage.getItem("pipeline.pdf.a:p:h2")).toBeNull();
});

it("reads a position saved per version, then forgets the per-version keys", async () => {
  localStorage.setItem("pipeline.pdf.a:p:h1", JSON.stringify({ page: 2 }));
  localStorage.setItem("pipeline.pdf.a:p:h0", JSON.stringify({ page: 1 }));
  localStorage.setItem(
    "pipeline.pdf.a:p/other.pdf",
    JSON.stringify({ page: 1 }),
  );
  render(
    <PdfReader
      documentKey="a:p:h1"
      positionKey="a:p"
      title="Paper"
      load={async () => "JVBERg=="}
    />,
  );
  await screen.findByText("of 2");
  await waitFor(() =>
    expect((last(mocks.viewers) as unknown as ViewerProbe).page).toBe(2),
  );
  expect(localStorage.getItem("pipeline.pdf.a:p:h1")).toBeNull();
  expect(localStorage.getItem("pipeline.pdf.a:p:h0")).toBeNull();
  expect(localStorage.getItem("pipeline.pdf.a:p/other.pdf")).not.toBeNull();
});
it("decodes every byte value of a base64 PDF", () => {
  const all = Array.from({ length: 256 }, (_, byte) => byte);
  const base64 = btoa(String.fromCharCode(...all));
  expect(Array.from(decodePdf(base64))).toEqual(all);
  expect(decodePdf("")).toEqual(new Uint8Array());
  expect(() => decodePdf("not base64!")).toThrow();
});
