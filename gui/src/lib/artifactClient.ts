import { invoke } from "@tauri-apps/api/core";
import type {
  ArtifactContent,
  PdfArtifactPage,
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
  read: (runId: string, relPath: string) =>
    invoke<ArtifactContent>("read_artifact", { runId, relPath }),
  page: (runId: string, page: number) =>
    invoke<ArtifactContent>("read_page_artifact", { runId, page }),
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
