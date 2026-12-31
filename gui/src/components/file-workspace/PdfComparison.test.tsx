import { useEffect } from "react";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { PdfPosition } from "./PdfReader";
const mocks = vi.hoisted(() => ({
  getDocument: vi.fn(),
  destroy: vi.fn(),
  rendered: vi.fn(),
  paint: vi.fn(),
  sizes: [] as number[][],
}));
vi.mock("pdfjs-dist/legacy/build/pdf.mjs", () => ({
  getDocument: mocks.getDocument,
}));
vi.mock("../../lib/fileWorkspaceClient", () => ({
  workspaceFileAdapter: ({ revisionId }: { revisionId: string }) => revisionId,
}));
vi.mock("./PdfReader", () => ({
  pdfBytes: (value: string) => value,
  default: function PdfReader({
    title,
    position,
    onPosition,
    capture,
    onDocument,
  }: {
    title: string;
    capture: string;
    onDocument?: (doc: unknown) => void;
    position?: PdfPosition;
    onPosition?: (p: PdfPosition) => void;
  }) {
    useEffect(() => {
      let active = true;
      const task = mocks.getDocument({ data: capture });
      void task.promise.then((pdf: unknown) => {
        if (active)
          onDocument?.({
            pdf,
            thumbnailRendered: (page: { pageNumber: number }) =>
              mocks.rendered(capture, page.pageNumber),
          });
      });
      return () => {
        active = false;
        onDocument?.(null);
        task.destroy();
      };
    }, [capture]);
    return (
      <div>
        <output aria-label={title}>
          {position
            ? `${position.page}/${position.scale}/${position.rotation}`
            : "independent"}
        </output>
        <button
          onClick={() => onPosition?.({ page: 2, scale: "1.5", rotation: 90 })}
        >
          Navigate {title}
        </button>
      </div>
    );
  },
}));
import PdfComparison from "./PdfComparison";
beforeEach(() => {
  vi.clearAllMocks();
  mocks.sizes = [];
  mocks.paint.mockResolvedValue(undefined);
  vi.stubGlobal("crypto", {
    subtle: {
      digest: async (_algorithm: string, pixels: Uint8ClampedArray) =>
        pixels.slice().buffer,
    },
  });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockImplementation(
    function (this: HTMLCanvasElement) {
      return {
        getImageData: () => ({
          data: new Uint8ClampedArray([Number(this.dataset.pixel), 0, 0, 255]),
        }),
      } as unknown as CanvasRenderingContext2D;
    },
  );
  mocks.getDocument.mockImplementation(({ data }: { data: string }) => ({
    promise: Promise.resolve({
      numPages: 2,
      getPage: async (page: number) => ({
        pageNumber: page,
        getViewport: ({ scale }: { scale: number }) => ({
          width: 100 * scale,
          height: 10000 * scale,
        }),
        render: ({ canvas }: { canvas: HTMLCanvasElement }) => {
          mocks.sizes.push([canvas.width, canvas.height]);
          canvas.dataset.pixel = String(
            page === 2 && data === "after" ? 3 : page,
          );
          return { promise: mocks.paint() };
        },
        cleanup: vi.fn(),
      }),
    }),
    destroy: mocks.destroy,
  }));
});
afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});
it("links navigation and finds changed pages with bounded canvases", async () => {
  render(
    <PdfComparison
      workspaceId="w"
      primary={{ id: "before", title: "Before" }}
      secondary={{ id: "after", title: "After" }}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Navigate Before" }));
  expect(screen.getByLabelText("After")).toHaveTextContent("2/1.5/90");
  await waitFor(() =>
    expect(
      screen.getByRole("button", { name: "Find changed pages" }),
    ).toBeEnabled(),
  );
  fireEvent.click(screen.getByRole("button", { name: "Find changed pages" }));
  await screen.findByText(/2 pages at thumbnail resolution\. 1 page differs\./);
  expect(mocks.sizes).toHaveLength(4);
  expect(mocks.rendered).toHaveBeenCalledTimes(4);
  for (const id of ["before", "after"])
    for (const page of [1, 2])
      expect(mocks.rendered).toHaveBeenCalledWith(id, page);
  for (const [width, height] of mocks.sizes) {
    expect(width).toBeLessThanOrEqual(320);
    expect(height).toBeLessThanOrEqual(480);
  }
  fireEvent.click(screen.getByRole("button", { name: "Next changed page" }));
  expect(screen.getByLabelText("Before")).toHaveTextContent("2/");
  expect(mocks.destroy).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("checkbox"));
  expect(screen.getByLabelText("After")).toHaveTextContent("independent");
});
it("returns both in-flight renders after stopping a comparison", async () => {
  let finish!: () => void;
  const pending = new Promise<void>((resolve) => {
    finish = resolve;
  });
  mocks.paint.mockReturnValue(pending);
  render(
    <PdfComparison
      workspaceId="w"
      primary={{ id: "before", title: "Before" }}
      secondary={{ id: "after", title: "After" }}
    />,
  );
  const start = screen.getByRole("button", { name: "Find changed pages" });
  await waitFor(() => expect(start).toBeEnabled());
  fireEvent.click(start);
  await waitFor(() => expect(mocks.paint).toHaveBeenCalledTimes(2));
  fireEvent.click(screen.getByRole("button", { name: "Stop comparison" }));
  expect(mocks.rendered).not.toHaveBeenCalled();
  finish();
  await waitFor(() => expect(mocks.rendered).toHaveBeenCalledTimes(2));
  expect(screen.getByText("Comparison stopped.")).toBeInTheDocument();
  expect(mocks.paint).toHaveBeenCalledTimes(2);
});
it("refuses an oversized comparison without reporting a partial scan as complete", async () => {
  mocks.getDocument.mockReturnValue({
    promise: Promise.resolve({ numPages: 5001 }),
    destroy: mocks.destroy,
  });
  render(
    <PdfComparison
      workspaceId="w"
      primary={{ id: "before", title: "Before" }}
      secondary={{ id: "after", title: "After" }}
    />,
  );
  await waitFor(() =>
    expect(
      screen.getByRole("button", { name: "Find changed pages" }),
    ).toBeEnabled(),
  );
  fireEvent.click(screen.getByRole("button", { name: "Find changed pages" }));
  await screen.findByText(/at most 5,000 pages/);
  expect(mocks.sizes).toHaveLength(0);
  expect(mocks.destroy).not.toHaveBeenCalled();
});
