import { artifactClient } from "./artifactClient";
import type { ArtifactContent } from "./artifactTypes";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { studioClient } from "./studioClient";
import type { FileKind } from "./fileKinds";
import { textBase64 } from "./textBase64";
export interface FilePreview {
  path: string;
  hash: string;
  bytes: number;
  text: string | null;
  base64: string | null;
  mime: string;
  editable: boolean;
  truncated: boolean;
  externalPath: string | null;
  scopeRoot?: string | null;
  /** Viewer chosen by the backend from the file's bytes. */
  kind?: FileKind;
  /** Opens a `pipeline-file` URL. Viewers fall back to `base64` without one. */
  streamToken?: string | null;
  rangeCapture?: boolean;
  /** Compared with `FileAdapter.stat` to notice changes on disk. */
  stamp?: string | null;
  modifiedMs?: number | null;
  /** The file is not UTF-8, so `text` is a read-only approximation. */
  approximateText?: boolean;
  /** How many of the file's bytes `text` covers. */
  textBytes?: number | null;
}
export interface FileListEntry {
  name: string;
  path: string;
  kind: "file" | "folder" | "link" | "other";
  size: number;
  modifiedMs: number;
  ignored: boolean;
  executable: boolean;
}
export interface FileListing {
  stamp?: string;
  directory: string;
  entries: FileListEntry[];
  truncated: boolean;
}
export interface FileStamp {
  unavailable?: string | null;
  path: string;
  kind: FileListEntry["kind"] | null;
  stamp: string | null;
  size: number;
  modifiedMs: number;
}
export interface FileTable {
  columns: string[];
  rows: (string | null)[][];
  start: number;
  pageSize: number;
  totalRows: number;
  /** For a workbook: the sheet's columns, of which `columns` has the first. */
  columnCount?: number;
  sheet: string | null;
  sheets: string[];
  /** Set for a streamed CSV or TSV file, where `totalRows` is the rows read so
   * far. It is the file's total only when `endReached` is true. */
  preview?: TablePreview;
  /** Missing cells whose code says more than "missing", by row of this page. */
  missingCodes?: { row: number; column: number; code: string }[];
  /** Column, then stored value or missing code, then what the file shows for
   * it: a Stata value label, or a date. Only values on this page are listed. */
  valueLabels?: Record<string, Record<string, string>>;
}
export interface DataVariable {
  name: string;
  label?: string;
  /** As the file declares it, such as `double`, `str12` or `int64`. */
  storageType: string;
  displayFormat?: string;
  /** The value-label set attached to the variable. */
  valueLabels?: string;
}
export interface ValueLabelSet {
  name: string;
  labels: { value: string; label: string }[];
  /** Entries not listed. */
  omitted?: number;
}
/** What a Stata or Parquet file declares about itself. No values are read. */
export interface DataDictionary {
  format: "stata" | "parquet";
  release?: string;
  writtenBy?: string;
  rows: number;
  /** Every variable in the file, including any past `variables`. */
  variableCount: number;
  label?: string;
  timestamp?: string;
  variables: DataVariable[];
  valueLabels: ValueLabelSet[];
  notes: string[];
  /** Rows can be read a page at a time through `FileAdapter.table`. */
  rowsReadable: boolean;
}
export interface TablePreview {
  /** Absent at the end of the file, and at a row too long to pass. */
  nextOffset: number | null;
  endReached: boolean;
  /** The widest row read, counting columns that are not shown. */
  columnCount: number;
  /** Cut cells as [data row, column]. A null row is the header. */
  clipped: [number | null, number][];
  /** Some bytes were not UTF-8, so those characters are replacements. */
  approximate: boolean;
  stamp: string;
}
/** Where a page of a CSV or TSV file continues, in the version that was read. */
export interface TableResume {
  offset: number;
  stamp: string;
}
export interface ImagePreview {
  base64: string;
  mime: string;
  width: number;
  height: number;
  sourceWidth: number;
  sourceHeight: number;
  pages: number;
}
export interface DocumentText {
  text: string;
  truncated: boolean;
}
export interface FileAdapter {
  reviewScope?: WorkspaceFileScope;
  id: string;
  artifactSessionId?: string;
  read: (path: string) => Promise<FilePreview>;
  /** Bytes inline, for images embedded in rendered Markdown. */
  readInline?: (path: string) => Promise<FilePreview>;
  save?: (file: FilePreview, text: string) => Promise<string>;
  /** Save text as a new file, and return its hash. Fails if the path is taken. */
  saveNew?: (path: string, text: string) => Promise<string>;
  reveal?: (path: string) => Promise<void>;
  external?: (path: string) => Promise<void>;
  openCopyWith?: (path: string) => Promise<void>;
  /** Stop serving a stream once its viewer closes. */
  release?: (token: string) => void;
  list?: (directory: string) => Promise<FileListing>;
  stat?: (paths: string[]) => Promise<FileStamp[]>;
  table?: (
    path: string,
    sheet: string | null,
    start: number,
    resume?: TableResume,
  ) => Promise<FileTable>;
  imagePreview?: (path: string) => Promise<ImagePreview>;
  documentText?: (path: string) => Promise<DocumentText>;
  /** The variables of a Stata or Parquet file, read without its rows. */
  dictionary?: (path: string) => Promise<DataDictionary>;
  createFile?: (path: string) => Promise<void>;
  createFolder?: (path: string) => Promise<void>;
  move?: (from: string, to: string) => Promise<void>;
  trash?: (path: string) => Promise<void>;
  /** Copy files from elsewhere on this computer into a project folder. */
  importFiles?: (directory: string, sources: string[]) => Promise<void>;
  /** Search the text of this folder's files. */
  search?: (query: string) => Promise<FileSearchResult>;
  /** Where a listed path is on this computer, for Copy full path. */
  absolutePath?: (path: string) => string;
}

/** A project-relative path under a folder on this computer, in its style. */
export function pathUnder(root: string, path: string): string {
  const windows = /^[A-Za-z]:[\\/]|^\\\\/.test(root);
  const separator = windows ? "\\" : "/";
  const base = root.replace(/[\\/]+$/, "");
  if (!path) return base && !/^[a-z]:$/i.test(base) ? base : root;
  return `${base}${separator}${windows ? path.replace(/\//g, "\\") : path}`;
}
export interface FileSearchMatch {
  path: string;
  line: number;
  text: string;
}
export interface FileSearchResult {
  matches: FileSearchMatch[];
  searchedFiles: number;
  /** Files left unsearched, for size, encoding, access, or being online-only. */
  skippedFiles: number;
  /**
   * Online-only cloud files (Dropbox, OneDrive), left unread rather than
   * downloaded. They are also counted in `skippedFiles`.
   */
  onlineOnlyFiles: number;
  truncated: boolean;
}
export class ExpiredStream extends Error {
  constructor() {
    super("The file view expired. Reload it to continue.");
  }
}
export const streamUrl = (token: string) =>
  convertFileSrc(token, "pipeline-file");

export const releaseFileStream = (token: string) =>
  void invoke("workbench_file_release", { token }).catch(() => undefined);

/**
 * Bytes from a stream URL. The server may answer a long range in parts, so
 * this continues until the requested span is complete or the file ends.
 */
export async function fetchRange(
  url: string,
  start: number,
  end: number,
  signal?: AbortSignal,
): Promise<Uint8Array> {
  const result = new Uint8Array(end - start);
  let filled = 0;
  while (filled < result.length) {
    const response = await fetch(url, {
      headers: { Range: `bytes=${start + filled}-${end - 1}` },
      signal,
    });
    if (response.status === 410) throw new ExpiredStream();
    // The stream server answers a range that starts at or past the end of the
    // file with 416 and `Content-Range: bytes */size`: the file has ended.
    if (response.status === 416) {
      const size = Number(
        response.headers.get("content-range")?.match(/^bytes \*\/(\d+)$/)?.[1],
      );
      if (filled > 0 || (Number.isFinite(size) && size <= start + filled))
        break;
    }
    if (response.status !== 206 && response.status !== 200)
      throw new Error(
        response.status === 409 || response.status === 404
          ? "This file changed on disk. Reload it to continue."
          : `The file could not be read (${response.status}).`,
      );
    const part = new Uint8Array(await response.arrayBuffer());
    if (!part.length) break;
    result.set(
      part.subarray(0, Math.min(part.length, result.length - filled)),
      filled,
    );
    filled += part.length;
  }
  return filled >= result.length ? result : result.subarray(0, filled);
}
export interface WorkspaceFileScope {
  workspaceId: string;
  checkpointId?: string | null;
  revisionId?: string | null;
}
export function workspaceFileAdapter(scope: WorkspaceFileScope): FileAdapter {
  const checkpointId = scope.checkpointId ?? null;
  const { workspaceId } = scope;
  const request = (path: string) => ({
    ...scope,
    checkpointId,
    revisionId: scope.revisionId ?? null,
    path,
  });
  const mutate = (action: Parameters<typeof studioClient.mutate>[1]) =>
    studioClient.mutate(workspaceId, action).then(() => undefined);
  return {
    reviewScope: scope,
    id: `workspace:${workspaceId}:${scope.revisionId ?? checkpointId ?? "working"}`,
    read: (path) =>
      invoke<FilePreview>("workbench_file_open", { request: request(path) }),
    readInline: (path) =>
      invoke<FilePreview>("workbench_file_read", { request: request(path) }),
    release: releaseFileStream,
    ...(!scope.revisionId
      ? {
          save: async (file: FilePreview, content: string) =>
            (
              await studioClient.mutate(workspaceId, {
                action: "saveText",
                checkpointId,
                path: file.path,
                expectedHash: file.hash,
                content,
              })
            ).hash,
          saveNew: async (path: string, content: string) =>
            (
              await studioClient.mutate(workspaceId, {
                action: "createFile",
                checkpointId,
                path,
                base64: textBase64(content),
              })
            ).hash,
          external: (path: string) =>
            invoke<void>("workbench_file_external", { request: request(path) }),
          reveal: (path: string) =>
            invoke<void>("workbench_file_reveal", { request: request(path) }),
          list: (directory: string) =>
            invoke<FileListing>("workbench_file_list", {
              request: { workspaceId, directory, checkpointId },
            }),
          stat: (paths: string[]) =>
            invoke<FileStamp[]>("workbench_file_stat", {
              request: { workspaceId, paths, checkpointId },
            }),
          table: (
            path: string,
            sheet: string | null,
            start: number,
            resume?: TableResume,
          ) =>
            invoke<FileTable>("workbench_file_table", {
              request: {
                workspaceId,
                path,
                checkpointId,
                sheet,
                start,
                resume: resume ?? null,
              },
            }),
          imagePreview: (path: string) =>
            invoke<ImagePreview>("workbench_file_image_preview", {
              workspaceId,
              checkpointId,
              path,
            }),
          documentText: (path: string) =>
            invoke<DocumentText>("workbench_file_document_text", {
              workspaceId,
              checkpointId,
              path,
            }),
          dictionary: (path: string) =>
            invoke<DataDictionary>("workbench_file_dictionary", {
              workspaceId,
              checkpointId,
              path,
            }),
          search: (query: string) =>
            invoke<FileSearchResult>("workbench_file_search", {
              request: { workspaceId, checkpointId, query },
            }),
        }
      : {}),
    // File operations act on the working folder only.
    ...(!scope.revisionId && !checkpointId
      ? {
          createFile: (path: string) =>
            mutate({
              action: "createFile",
              checkpointId: null,
              path,
              base64: "",
            }),
          createFolder: (path: string) =>
            mutate({ action: "createFolder", path }),
          move: (from: string, to: string) =>
            mutate({ action: "moveEntry", from, to }),
          trash: (path: string) => mutate({ action: "trashEntry", path }),
          importFiles: async (directory: string, sources: string[]) => {
            for (const source of sources)
              await mutate({ action: "importFile", directory, source });
          },
        }
      : {}),
  };
}
export const UNRETAINED_ARTIFACT =
  "This file was not retained in the run’s artifact manifest.";
function artifactMime(kind: string, path: string) {
  const suffix = path.split(".").pop()?.toLowerCase();
  return kind === "pdf"
    ? "application/pdf"
    : kind === "image"
      ? ({
          jpg: "image/jpeg",
          jpeg: "image/jpeg",
          svg: "image/svg+xml",
          webp: "image/webp",
          gif: "image/gif",
        }[suffix ?? ""] ?? "image/png")
      : "text/plain";
}
/**
 * A `data:` URL for an image retained by a run. No stream token is opened:
 * the bytes are inline, so nothing would use or release one.
 */
export async function readArtifactImage(runId: string, path: string) {
  const content = await artifactClient.read(runId, path);
  if (content.kind !== "image" || !content.base64)
    throw new Error("Image not retained in this run");
  return `data:${artifactMime(content.kind, path)};base64,${content.base64}`;
}
/** The extensions the backend streams; it treats the same ones as PDF or image. */
const STREAMED_ARTIFACT = /\.(pdf|png|jpe?g|gif|webp|svg)$/i;
export function artifactFileAdapter(
  runId: string,
  paths: string[],
): FileAdapter {
  const allowed = new Set(paths);
  const preview = (
    path: string,
    content: ArtifactContent,
    streamToken: string | null,
    base64: string | null,
  ): FilePreview => ({
    path,
    hash: "",
    bytes: content.bytes,
    text: content.text,
    base64,
    streamToken,
    mime: artifactMime(content.kind, path),
    editable: false,
    truncated: content.truncated,
    externalPath: content.abs_path,
  });
  return {
    id: `run:${runId}`,
    // A viewer streams PDFs and images, so their bytes are read inline only
    // when no stream can be opened.
    read: async (path) => {
      if (!allowed.has(path)) throw new Error(UNRETAINED_ARTIFACT);
      const streamToken = STREAMED_ARTIFACT.test(path)
        ? await artifactClient.stream(runId, path).catch(() => null)
        : null;
      let content: ArtifactContent;
      try {
        content = await artifactClient.read(runId, path, {
          inline: !streamToken,
        });
      } catch (error) {
        if (streamToken) releaseFileStream(streamToken);
        throw error;
      }
      const base64 =
        content.kind === "pdf" && !streamToken
          ? await artifactClient.pdfBytes(runId, path)
          : content.base64;
      return preview(path, content, streamToken, base64);
    },
    /** Bytes inline and no stream, for images embedded in rendered Markdown. */
    readInline: async (path) => {
      if (!allowed.has(path)) throw new Error(UNRETAINED_ARTIFACT);
      const content = await artifactClient.read(runId, path);
      const base64 =
        content.kind === "pdf"
          ? await artifactClient.pdfBytes(runId, path)
          : content.base64;
      return preview(path, content, null, base64);
    },
    release: releaseFileStream,
    reveal: (path) => artifactClient.reveal(runId, path),
    external: (path) => artifactClient.open({ runId, relPath: path }),
  };
}
