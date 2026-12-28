import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { expect, it, vi } from "vitest";
import type { PDFDocumentProxy } from "pdfjs-dist/legacy/build/pdf.mjs";
import PdfThumbnails from "./PdfThumbnails";

it("returns completed and cancelled page renders to their reader", async () => {
  const onRendered = vi.fn();
  const pages = [1, 2].map((pageNumber) => ({
    pageNumber,
    getViewport: () => ({ width: 100, height: 140 }),
    render: vi.fn(() => {
      let cancel!: () => void;
      const promise = new Promise<void>((resolve, reject) => {
        cancel = () => reject(new Error("Cancelled"));
        if (pageNumber === 1) resolve();
      });
      return { promise, cancel };
    }),
  }));
  const pdf = {
    numPages: 2,
    getPage: async (number: number) => pages[number - 1],
  } as unknown as PDFDocumentProxy;
  const { unmount } = render(
    <PdfThumbnails
      pdf={pdf}
      page={1}
      labels={[]}
      onPage={vi.fn()}
      onRendered={onRendered}
    />,
  );
  await waitFor(() => expect(onRendered).toHaveBeenCalledWith(pages[0]));
  expect(onRendered).toHaveBeenCalledTimes(1);
  unmount();
  await waitFor(() => expect(onRendered).toHaveBeenCalledWith(pages[1]));
  expect(onRendered).toHaveBeenCalledTimes(2);
});

it("cancels previews scrolled out of view and keeps landscape previews inside their slots", async () => {
  const tasks: Array<{ cancel: ReturnType<typeof vi.fn> }> = [];
  const renderPage = vi.fn(() => {
    const task = { cancel: vi.fn(), promise: new Promise<void>(() => {}) };
    tasks.push(task);
    return task;
  });
  const pdf = {
    numPages: 500,
    getPage: vi.fn(async () => ({
      getViewport: ({ scale }: { scale: number }) => ({
        width: 800 * scale,
        height: 400 * scale,
      }),
      render: renderPage,
    })),
  } as unknown as PDFDocumentProxy;
  const { container, unmount } = render(
    <PdfThumbnails pdf={pdf} page={1} labels={[]} onPage={vi.fn()} />,
  );
  await waitFor(() => expect(renderPage).toHaveBeenCalledTimes(6));
  const canvas = container.querySelector("canvas")!;
  expect(Number.parseFloat(canvas.style.width)).toBeCloseTo(110);
  expect(Number.parseFloat(canvas.style.height)).toBeCloseTo(55);
  const initial = [...tasks];
  fireEvent.scroll(screen.getByLabelText("Page thumbnails"), {
    target: { scrollTop: 50 * 176 },
  });
  await waitFor(() => expect(renderPage).toHaveBeenCalledTimes(15));
  expect(initial.every((task) => task.cancel.mock.calls.length === 1)).toBe(
    true,
  );
  expect(container.querySelectorAll("canvas")).toHaveLength(9);
  unmount();
  expect(tasks.every((task) => task.cancel.mock.calls.length === 1)).toBe(true);
});

it("does not render late page requests after the sidebar closes", async () => {
  let resolvePage!: (page: unknown) => void;
  const renderPage = vi.fn();
  const pdf = {
    numPages: 1,
    getPage: () =>
      new Promise((resolve) => {
        resolvePage = resolve;
      }),
  } as unknown as PDFDocumentProxy;
  const { unmount } = render(
    <PdfThumbnails pdf={pdf} page={1} labels={[]} onPage={vi.fn()} />,
  );
  unmount();
  await act(async () => resolvePage({ render: renderPage }));
  expect(renderPage).not.toHaveBeenCalled();
});
