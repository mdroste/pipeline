import { useRef, useState } from "react";
import type { PDFDocumentProxy } from "pdfjs-dist";
import {
  findOnPages,
  mapPdfPassage,
  reviewClient,
  type MappedPassage,
  type PageAnchor,
} from "../../lib/passageReview";
import type { WorkspaceFileScope } from "../../lib/fileWorkspaceClient";
import type { BuildReceipt } from "../../lib/studioClient";
import { appEvents } from "../../lib/appEvents";
import { ReviewSheet, type PassageRequest } from "./PassageReview";
import { Button } from "../../ui";
import { useViewerControlSize } from "./PaneTools";

export default function PdfPassageReview({
  requested,
  readOnly,
  clearRequest,
  scope,
  documentKey,
  title,
  pdf,
  selection,
  build,
  buffer,
  onReveal,
  onSource,
  onEdits,
  hash,
}: {
  readOnly?: boolean;
  requested?: PassageRequest<PageAnchor> | null;
  clearRequest: () => void;
  scope: WorkspaceFileScope;
  documentKey: string;
  title: string;
  pdf: PDFDocumentProxy;
  selection: PageAnchor;
  build?: BuildReceipt;
  buffer?: import("../../lib/passageReview").ReviewBuffer;
  hash?: string;
  onReveal: (a: PageAnchor) => void;
  onSource?: (m: MappedPassage) => void;
  onEdits?: (id: string) => void;
}) {
  const trigger = useRef<HTMLButtonElement>(null);
  const size = useViewerControlSize();
  const [open, setOpen] = useState(false);
  const ws = scope.workspaceId;
  const rev = scope.revisionId;
  const lookup = async () => {
    if (build?.sourceScope) return build;
    if (rev) return reviewClient.build(ws, rev, null, build?.executionId);
    let digest = hash;
    if (!digest || !/^[a-f0-9]{64}$/i.test(digest)) {
      const info = await pdf.getDownloadInfo();
      if (info.length > 128 * 1024 * 1024)
        throw new Error(
          "Open the captured build in Documents to find its source.",
        );
      const bytes = await pdf.getData();
      digest = Array.from(
        new Uint8Array(
          await crypto.subtle.digest("SHA-256", new Uint8Array(bytes)),
        ),
        (n) => n.toString(16).padStart(2, "0"),
      ).join("");
    }
    return reviewClient.build(ws, null, digest);
  };
  const key =
    hash && /^[a-f0-9]{64}$/i.test(hash)
      ? "pdf-bytes:" + hash
      : rev
        ? "revision:" + rev
        : "pdf:" + documentKey;
  return (
    <>
      <Button
        ref={trigger}
        size={size}
        variant="quiet"
        tooltip="Comment, find source, or revise a passage"
        aria-haspopup="dialog"
        onClick={() => setOpen(true)}
      >
        Comments
      </Button>
      {(open || requested) && (
        <ReviewSheet
          key={ws + key}
          // In Files the button is in the pane's toolbar, outside the reader.
          host={trigger.current?.closest<HTMLElement>(
            ".file-pane, .pdf-reader",
          )}
          readOnly={readOnly}
          document={{ workspaceId: ws, key, title }}
          selection={requested?.anchor ?? selection}
          initialIntent={requested?.intent}
          buffer={buffer}
          checkpointId={scope.checkpointId}
          onClose={() => {
            setOpen(false);
            clearRequest();
          }}
          onEdits={
            onEdits ??
            (() =>
              appEvents.emit("workspace-destination", {
                workspaceId: ws,
                tab: "edits",
              }))
          }
          onReveal={(a) => {
            if (!("page" in a)) return;
            if (a.region) onReveal(a);
            else
              void findOnPages(a, pdf.numPages, async (page) =>
                (await (await pdf.getPage(page)).getTextContent()).items
                  .map((item) => ("str" in item ? item.str : ""))
                  .join(" "),
              ).then(onReveal);
          }}
          findSource={async (a) => {
            const receipt = await lookup();
            if (!receipt)
              throw new Error(
                "Pipeline has no captured build for this PDF. Its comments are available here.",
              );
            if (!a.point && a.region) {
              const page = await pdf.getPage(a.page);
              const [x0, y0, x1, y1] = page.view;
              const [x, y, w, h] = a.region;
              a = {
                ...a,
                point: {
                  x: (x + w / 2) * (x1 - x0),
                  y: (y + h / 2) * (y1 - y0),
                },
              };
            }
            if (!a.quote.trim() && !a.point)
              throw new Error(
                "Select PDF text or draw a region around the line, then open Comments.",
              );
            return mapPdfPassage(ws, receipt, a);
          }}
          openSource={
            onSource ??
            ((m) => {
              if (!m.source.checkpointId)
                appEvents.emit("open-file", {
                  workspaceId: ws,
                  location: { path: m.source.path, line: m.anchor.line },
                });
            })
          }
          canOpenSource={(m) => Boolean(onSource) || !m.source.checkpointId}
        />
      )}
    </>
  );
}
