import { invoke } from "@tauri-apps/api/core";
import type {
  ArtifactContent,
  PageRegionImage,
  PdfArtifactPage,
  RunExhibit,
  RunExhibitPart,
  RunManifest,
} from "./artifactTypes";

/** Reads remain authorized and bounded by the owning Workflow backend. */
export const artifactClient = {
  open: (args: { runId: string; relPath?: string }) =>
    invoke<void>("open_run_artifact", args),
  reveal: (runId: string, relPath: string) =>
    invoke<void>("reveal_run_artifact", { runId, relPath }),
  manifest: (runId: string) =>
    invoke<RunManifest>("get_run_manifest", { runId }),
  /** With `inline: false`, an image's bytes stay out of the reply; its
   * viewer streams them instead. */
  read: (runId: string, relPath: string, options?: { inline?: boolean }) =>
    invoke<ArtifactContent>(
      "read_artifact",
      options?.inline === false
        ? { runId, relPath, inline: false }
        : { runId, relPath },
    ),
  page: (runId: string, page: number) =>
    invoke<ArtifactContent>("read_page_artifact", { runId, page }),
  /** The figures and tables of the reviewed document. */
  exhibits: (runId: string) =>
    invoke<RunExhibit[]>("list_run_exhibits", { runId }),
  /** Part of a page, for an exhibit with no saved image of its own. */
  pageRegion: (
    runId: string,
    page: number,
    region: NonNullable<RunExhibitPart["region"]>,
    pageSize: NonNullable<RunExhibitPart["page_size"]>,
  ) =>
    invoke<PageRegionImage>("read_run_page_region", {
      runId,
      page,
      region,
      pageSize,
    }),
  pdfPage: (runId: string, relPath: string, page: number) =>
    invoke<PdfArtifactPage>("read_pdf_artifact_page", { runId, relPath, page }),
  pdfBytes: (runId: string, relPath?: string) =>
    invoke<string>("read_pdf_artifact_bytes", { runId, relPath }),
  /** The same checked PDF bytes as binary. Tauri sends a raw response as an
   * ArrayBuffer, or as a number array where the webview lacks binary IPC. */
  pdfRaw: async (runId: string, relPath?: string) =>
    new Uint8Array(
      await invoke<ArrayBuffer | number[]>("read_pdf_artifact_raw", {
        runId,
        relPath,
      }),
    ),
  /** A `pipeline-file` token for a retained PDF or image. */
  stream: (runId: string, relPath: string) =>
    invoke<string>("open_run_artifact_stream", { runId, relPath }),
};
