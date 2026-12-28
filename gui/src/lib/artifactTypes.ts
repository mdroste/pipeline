// App-owned Workflow artifact contracts; no component or runtime imports.

export interface ArtifactEntry {
  rel_path: string;
  label: string;
  kind: string;
  bytes: number;
  sha256: string;
  group: string;
}

export interface PageArtifactIndex {
  count: number;
  digit_width: number;
  extension: string;
  total_bytes: number;
}

export interface RunManifest {
  input_identity?: { review_handoff_id?: string | null };
  author_note?: string | null;
  /** Run-relative readable copies, keyed by workflow input or optional document. */
  extra_inputs?: Record<string, string>;
  /** Selected paths supply names only. Sources opens the saved copy. */
  extra_input_sources?: Record<string, string>;
  artifact_schema_version?: number;
  run_id: string;
  created: string;
  input_path: string;
  input_mode: string;
  input_interpretation?: string;
  profile_id?: string;
  profile_name: string;
  specialist_catalog_revision?: string;
  provider: string;
  artifacts: ArtifactEntry[];
  page_artifacts?: PageArtifactIndex | null;
  status?: string;
  duration_secs?: number;
  usage?: {
    input_tokens?: number;
    output_tokens?: number;
    cached_input_tokens?: number;
    cache_write_input_tokens?: number;
  };
  title?: string;
}

export interface ArtifactContent {
  kind: string;
  bytes: number;
  text: string | null;
  base64: string | null;
  truncated: boolean;
  abs_path: string;
}

/** One page of a figure or table, or one image file of it. */
export interface RunExhibitPart {
  page: number | null;
  /** A saved image of this part. */
  rel_path: string | null;
  /** Where it is on the page: left, top, right, bottom, in `page_size`. */
  region: [number, number, number, number] | null;
  page_size: [number, number] | null;
}

/** A figure or table of the reviewed document. */
export interface RunExhibit {
  id: string;
  kind: "figure" | "table";
  /** "Figure 4", or "" when the source gives no number. */
  label: string;
  title: string;
  notes: string;
  appendix: boolean;
  parts: RunExhibitPart[];
  panels: { letter: string | null; title: string; rel_paths: string[] }[];
  /** The table as the review read it. */
  text: { format: "html" | "latex"; content: string } | null;
}

/** An image, and the part of it to show when it is a whole page. */
export interface PageRegionImage {
  mime: string;
  base64: string;
  /** Left, top, right, bottom as shares of the image. */
  crop: [number, number, number, number] | null;
}

export interface PdfArtifactPagePreview {
  page: number;
  has_previous: boolean;
  has_next: boolean;
  base64: string;
}

export interface PdfArtifactPage extends PdfArtifactPagePreview {
  prefetched_next?: PdfArtifactPagePreview | null;
}

export interface DocumentRepresentation {
  format: string;
  content: unknown;
}

export interface DocumentNode {
  id: string;
  kind: string;
  order: number;
  page?: number;
  parent_id?: string;
  label?: string;
  number?: string;
  text: string;
  asset_ids: string[];
  representations: DocumentRepresentation[];
  provenance: {
    origin_id: string;
    method: string;
    confidence?: number;
  };
}

export interface DocumentAsset {
  id: string;
  kind: string;
  label: string;
  rel_path: string;
  media_type: string;
  page?: number;
  width?: number;
  height?: number;
  provenance: {
    origin_id: string;
    method: string;
    confidence?: number;
  };
}

export interface DocumentBundle {
  schema_version: string;
  bundle_id: string;
  source_kind: string;
  origins: Array<{ id: string; kind: string; path: string; role: string }>;
  pages: Array<{
    number: number;
    label: string;
    asset_id?: string;
    width?: number;
    height?: number;
  }>;
  nodes: DocumentNode[];
  assets: DocumentAsset[];
  links?: Array<{ from_id: string; to_id: string; kind: string }>;
  extraction: { method: string; source_path: string; paper_hash: string };
  quality: Array<{ severity: string; scope: string; message: string }>;
}

export interface ArtifactExplorerProps {
  runId: string;
  /** Rendered if the manifest can't be loaded (run dir missing, etc.). */
  fallbackMarkdown: string;
  /** Background work started by the report workspace before Sources opens. */
  preload?: ArtifactExplorerPreload | null;
  /** External navigation request, for example from an evidence-linked issue. */
  selectionRequest?: ArtifactSelectionRequest | null;
  /** A narrow pane beside the findings: no file list and no file tabs. */
  compact?: boolean;
  /** A way back to where the request came from, such as a finding. */
  returnTo?: SourceReturn | null;
  /** The report's step results, for each reviewer's number of findings. */
  stepOutputs?: readonly {
    step_id: string;
    raw_text: string;
    skipped?: boolean;
  }[];
}

export interface ArtifactSelectionRequest {
  key: number;
  page?: number;
  relPath?: string;
  line?: number;
  fragment?: string;
  /** The cited quotation, marked in text and shown above a page image. */
  quote?: string;
}

/** A link in the source toolbar back to the finding that opened it. */
export interface SourceReturn {
  label: string;
  onReturn: () => void;
}

export type ArtifactSelectionTarget = Omit<ArtifactSelectionRequest, "key">;

export interface ArtifactExplorerPreload {
  runId: string;
  manifest: Promise<RunManifest>;
  readableDocument: Promise<ArtifactContent>;
}
