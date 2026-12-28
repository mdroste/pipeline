// PdfReader's document plumbing: reading bytes from base64, serving PDF.js's
// byte-range requests from a stream URL, page bounds, saved positions, and the
// words a load failure uses. The viewer itself stays in PdfReader.
import {
  PDFDataRangeTransport,
  type PDFDocumentProxy,
  type PDFPageProxy,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import type { PDFViewer } from "pdfjs-dist/legacy/web/pdf_viewer.mjs";
import { fetchRange, ExpiredStream } from "../../lib/fileWorkspaceClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** Sidebar and comparison previews share pages with the main viewer. PDF.js
 * releases their image data and drawing commands only outside its page buffer.
 * A render may finish after this reader has closed or switched documents. */
export function readerDocument(pdf: PDFDocumentProxy, viewer: PDFViewer) {
  return {
    pdf,
    thumbnailRendered(pdfPage: PDFPageProxy) {
      if (viewer.pdfDocument !== pdf) return;
      viewer.eventBus.dispatch("thumbnailrendered", {
        source: pdf,
        pageNumber: pdfPage.pageNumber,
        pdfPage,
      });
    },
  };
}
export type ReaderDocument = ReturnType<typeof readerDocument>;

/** A whole page number within 1..count, or null for a value that is not a number. */
export function pageWithin(value: unknown, count: number): number | null {
  const n = Math.round(Number(value));
  return Number.isFinite(n) ? Math.max(1, Math.min(count, n)) : null;
}
/** Serves PDF.js's byte requests from a stream URL, so a large file opens at once. */
export function rangeTransport(
  size: number,
  latestUrl: () => string,
  signal: AbortSignal,
  onError: (error: unknown) => void,
  renew?: (url: string) => Promise<string>,
) {
  class StreamTransport extends PDFDataRangeTransport {
    // A touched file keeps its document but gets a new URL, and the old one
    // stops working, so each request takes the newest.
    requestDataRange(begin: number, end: number) {
      const attempt = (url: string, canRenew = true): void => {
        fetchRange(url, begin, end, signal).then(
          (bytes) => this.onDataRange(begin, bytes),
          (error) => {
            if (signal.aborted) return;
            if (latestUrl() !== url) attempt(latestUrl(), canRenew);
            else if (error instanceof ExpiredStream && renew && canRenew)
              void renew(url).then((next) => {
                if (!signal.aborted) attempt(next, false);
              }, onError);
            else onError(error);
          },
        );
      };
      attempt(latestUrl());
    }
  }
  return new StreamTransport(size, null);
}
export const pdfBytes = (pdf: string | Uint8Array) =>
  typeof pdf === "string" ? decodePdf(pdf) : pdf;
export function decodePdf(base64: string): Uint8Array {
  const value = atob(base64);
  // An indexed loop: `Uint8Array.from` with a map callback runs one callback
  // per byte through the iterator protocol, about 60 times slower.
  const bytes = new Uint8Array(value.length);
  for (let index = 0; index < value.length; index++)
    bytes[index] = value.charCodeAt(index);
  return bytes;
}
/** Earlier positions saved per version, under `pipeline.pdf.<positionKey>:<hash>`. */
export function forgetVersionPositions(positionKey: string) {
  const prefix = `pipeline.pdf.${positionKey}:`;
  try {
    for (let index = localStorage.length - 1; index >= 0; index--) {
      const key = localStorage.key(index);
      if (key?.startsWith(prefix) && !key.slice(prefix.length).includes("/"))
        localStorage.removeItem(key);
    }
  } catch {
    /* Optional layout. */
  }
}
/** A failure to load or draw the PDF, in the words its notice uses. */
export const pdfError = (cause: unknown) =>
  `Couldn't show this PDF. ${workbenchErrorMessage(cause)}`;
