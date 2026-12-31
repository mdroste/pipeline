import { expect, it, vi } from "vitest";
import {
  AnnotationEditorType,
  getDocument,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import { EventBus, PDFViewer } from "pdfjs-dist/legacy/web/pdf_viewer.mjs";
import { readerDocument } from "./pdfDocument";

/** Two pages with a filled square, with no external assets or fonts. */
function twoPages() {
  const page =
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 72 72] /Contents 5 0 R >>";
  const drawing = "0 0 16 16 re f\n";
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>",
    page,
    page,
    `<< /Length ${drawing.length} >>\nstream\n${drawing}endstream`,
  ];
  let pdf = "%PDF-1.4\n";
  const size = objects.length + 1;
  let table = `xref\n0 ${size}\n0000000000 65535 f \n`;
  objects.forEach((body, i) => {
    table += `${String(pdf.length).padStart(10, "0")} 00000 n \n`;
    pdf += `${i + 1} 0 obj\n${body}\nendobj\n`;
  });
  return new TextEncoder().encode(
    `${pdf}${table}trailer\n<< /Root 1 0 R /Size ${size} >>\nstartxref\n${pdf.length}\n%%EOF\n`,
  );
}

it("lets PDF.js release only previews outside the current reader’s page buffer", async () => {
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      disconnect() {}
    },
  );
  const lifetime = new AbortController();
  const task = getDocument({ data: twoPages() });
  try {
    const pdf = await task.promise;
    const eventBus = new EventBus();
    const container = document.createElement("div");
    const options = {
      container,
      viewer: container.appendChild(document.createElement("div")),
      eventBus,
      abortSignal: lifetime.signal,
      annotationEditorMode: AnnotationEditorType.DISABLE,
    };
    const viewer = new PDFViewer(options);
    viewer.setDocument(pdf);
    await viewer.pagesPromise;
    const first = await pdf.getPage(1);
    const second = await pdf.getPage(2);
    const kept = await first.getOperatorList();
    const released = await second.getOperatorList();
    // PDFViewer adds the page to its buffer when the main render starts.
    eventBus.dispatch("pagerender", { pageNumber: 1 });
    const reader = readerDocument(pdf, viewer);
    reader.thumbnailRendered(first);
    reader.thumbnailRendered(second);
    expect(await first.getOperatorList()).toBe(kept);
    const redrawn = await second.getOperatorList();
    expect(redrawn).not.toBe(released);
    expect(redrawn).toEqual(released);
    viewer.setDocument(null);
    const offscreen = vi.spyOn(second, "cleanup");
    reader.thumbnailRendered(second);
    expect(offscreen).not.toHaveBeenCalled();
  } finally {
    lifetime.abort();
    await task.destroy();
    vi.unstubAllGlobals();
  }
});
