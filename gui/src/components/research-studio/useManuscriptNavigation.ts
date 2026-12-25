import { mapPdfPassage, reviewClient } from "../../lib/passageReview";
/** Source/PDF position and SyncTeX mapping. File transitions use an intent. */
import { useState, useRef } from "react";
import type { PdfPosition } from "../file-workspace/PdfReader";
import type { SourceLineRequest } from "../file-workspace/SourceEditor";
import { studioClient } from "../../lib/studioClient";
import type { BuildReceipt } from "../../lib/studioTypes";
import type { useStudioAction } from "./useStudioAction";
export function useManuscriptNavigation({
  workspaceId,
  receipt,
  prefix,
  run,
  navigateSource,
}: {
  workspaceId: string;
  receipt: BuildReceipt | undefined;
  prefix: string;
  run: ReturnType<typeof useStudioAction>["run"];
  navigateSource: (
    target: string,
    line: number,
    checkpoint: string | null,
  ) => Promise<void>;
}) {
  const [sync, setSync] = useState("");
  const [syncCandidates, setSyncCandidates] = useState<
    import("../../lib/studioClient").SyncResult["candidates"]
  >([]);
  // The Source line field stays local; only explicit actions move the editor.
  const [sourceLine, setSourceLine] = useState("1");
  const [sourcePassage, setSourcePassage] = useState<{
    start: number;
    end: number;
    line: number;
    quote: string;
  } | null>(null);
  const [sourceRequest, setSourceRequest] = useState<SourceLineRequest | null>(
    null,
  );
  const [pdfPage, setPdfPage] = useState(1);
  const pdfPosition = useRef<PdfPosition>({ page: 1 });
  const showSync = async (request: {
    sourcePath?: string;
    line?: number;
    page?: number;
    x?: number;
    y?: number;
  }) => {
    if (!receipt) return;
    const mapped = await studioClient.sync(
      workspaceId,
      receipt.executionId,
      request.sourcePath?.startsWith(prefix)
        ? { ...request, sourcePath: request.sourcePath.slice(prefix.length) }
        : request,
    );
    setSync(mapped.result);
    setSyncCandidates(mapped.candidates);
    if (mapped.candidates[0]?.page) setPdfPage(mapped.candidates[0].page);
  };
  // Reveal a line without taking focus from the control that asked for it.
  const revealLine = (line: number) => {
    setSourceLine(String(line));
    setSourceRequest({ line });
  };
  /** Follow a click in the PDF back to its source line. */
  const fromPdf = (point: { page: number; x: number; y: number }) =>
    run(async () => {
      if (!receipt) return;
      const revision = receipt.pdf?.revision?.id;
      const build = receipt.sourceScope
        ? receipt
        : revision
          ? await reviewClient.build(
              workspaceId,
              revision,
              null,
              receipt.executionId,
            )
          : null;
      if (!build)
        throw new Error(
          "Open Comments and select PDF text to look for the source.",
        );
      const found = await mapPdfPassage(workspaceId, build, {
        page: point.page,
        point: { x: point.x, y: point.y },
        quote: "",
        region: null,
      });
      if (found.length !== 1)
        throw new Error(
          found.length
            ? "Several source passages match. Choose one using Find source in Comments."
            : "Select text or a region and use Find source in Comments.",
        );
      const match = found[0];
      await navigateSource(
        match.source.path,
        match.anchor.line,
        match.source.checkpointId,
      );
    });
  return {
    sync,
    syncCandidates,
    sourceLine,
    setSourceLine,
    sourcePassage,
    setSourcePassage,
    sourceRequest,
    setSourceRequest,
    pdfPage,
    setPdfPage,
    pdfPosition,
    showSync,
    revealLine,
    fromPdf,
  };
}

export type ManuscriptNavigationState = ReturnType<
  typeof useManuscriptNavigation
>;
