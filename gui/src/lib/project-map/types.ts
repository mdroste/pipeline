/** The project map as the backend reads it. See `workbench/project/map.rs`. */

export type ExhibitState =
  | "current"
  | "behind_script"
  | "behind_data"
  | "not_in_code"
  | "missing"
  | "unknown"
  | "in_paper"
  /** A Word paper holds an earlier copy of the picture's file. */
  | "older_copy";
/** How a script's target was matched to a file; `chunk` for a code chunk
 * of a Quarto or R Markdown paper that makes it as the paper renders. */
export type MatchLevel = "path" | "file_name" | "pattern" | "chunk";
/** What the paper is written in. Empty in a reading kept from before the map
 * read other formats, which was TeX. */
export type PaperFormat = "tex" | "quarto" | "rmarkdown" | "word" | "";

export interface MapPaper {
  root: string;
  title: string | null;
  authors: string | null;
  summary: string | null;
  words: number;
  files: string[];
  others: string[];
  format?: PaperFormat;
  /** The file a Quarto or R Markdown render last wrote. */
  rendered?: string | null;
  /** A Word paper's own record of its last save. */
  saved?: { at: string | null; by: string | null; pages: number | null } | null;
}
export interface MapSection {
  id: string;
  number: string;
  title: string;
  level: number;
  appendix: boolean;
  path: string;
  line: number;
  /** Includes its subsections. */
  words: number;
  parent: string | null;
}
export interface MapProducer {
  script: string;
  line: number;
  statement: string;
  match: MatchLevel;
}
export interface MapExhibitFile {
  path: string;
  exists: boolean;
  changedMs: number | null;
  producers: MapProducer[];
  /** For a picture stored in a Word paper: `same` bytes as this file, an
   * `older` copy of it, or only `named` for it. */
  copy?: "same" | "older" | "named" | null;
}
export interface MapFreshness {
  state: ExhibitState;
  because: string | null;
  becauseMs: number | null;
  upstream?: Record<string, string>;
  writtenMs: number | null;
  basis: "git" | "file_times" | null;
}
export interface MapExhibit {
  id: string;
  kind: "figure" | "table";
  number: string | null;
  page: string | null;
  label: string | null;
  caption: string | null;
  path: string;
  line: number;
  /** The top-level section it sits in. */
  section: string | null;
  /** The top-level section whose text refers to it; null when none does. */
  discussedIn?: string | null;
  files: MapExhibitFile[];
  state: MapFreshness;
}
export interface MapLink {
  path: string;
  line: number;
  match: MatchLevel;
}
export interface MapScript {
  path: string;
  language: string;
  writes: MapLink[];
  reads: MapLink[];
  calls: string[];
  order: number | null;
  changedMs: number | null;
}
export interface MapReference {
  label: string;
  path: string;
  line: number;
  snippet: string;
  closest: string | null;
  closestPath: string | null;
  closestLine: number | null;
}
export interface MapMarker {
  /** `TODO`, `FIXME`, `XXX`; in a Word paper also `COMMENT`, `INSERTION`
   * and `DELETION`. */
  kind: string;
  text: string;
  path: string;
  line: number;
  section: string | null;
  /** Who wrote a Word comment or made a tracked change, and when. */
  author?: string | null;
  date?: string | null;
}
export interface MapNumber {
  key: string;
  status: "matches" | "changed";
  value: string;
  path: string;
  line: number;
  snippet: string;
  section: string | null;
  exhibit: string;
  table: string;
  row: string;
  column: string;
  now: string | null;
}
export interface MapFolderRole {
  path: string;
  files: number;
  bytes: number;
  languages: Record<string, number>;
}
export interface MapRoles {
  slides: string[];
  code: MapFolderRole[];
  outputs: MapFolderRole[];
  data: MapFolderRole[];
  mainScript: string | null;
  bibliographies: string[];
}
/** The PDF LaTeX left, the file a render wrote, or a Word paper itself. */
export interface MapBuilt {
  pdf: string;
  pages: number | null;
  /** When it was built, rendered or saved. */
  builtMs: number | null;
  behind: string | null;
  behindMs: number | null;
  /** Who saved a Word paper last. */
  by?: string | null;
}
export interface ProjectMap {
  state: "ready" | "no_paper" | "empty";
  paper: MapPaper | null;
  sections: MapSection[];
  /** Which lines of which file of the paper each top-level section holds. */
  extents?: MapExtent[];
  exhibits: MapExhibit[];
  scripts: MapScript[];
  references: MapReference[];
  markers: MapMarker[];
  numbers: MapNumber[];
  unusedOutputs: string[];
  roles: MapRoles;
  numbering: {
    source: "aux" | "captions" | "order" | "";
    path: string | null;
  };
  coverage: {
    texFiles: number;
    codeFiles: number;
    complete: boolean;
    skipped: { path: string; reason: string }[];
    notes: string[];
  };
  built: MapBuilt | null;
  readAt: string;
  /** Theorems, lemmas, assumptions and the like, each with its proof. */
  statements?: MapStatement[];
  /** What each slide deck includes. */
  decks?: MapDeck[];
}

export interface MapStatement {
  id: string;
  /** `Theorem`, `Lemma`, `Assumption` and so on. */
  kind: string;
  number: string | null;
  label: string | null;
  title: string | null;
  path: string;
  line: number;
  /** The statement's last line. */
  to: number;
  section: string | null;
  proof: { path: string; line: number; to: number } | null;
  /** Statements its text or its proof cites, by id. */
  uses: string[];
}
export interface MapDeckFile {
  path: string;
  exists: boolean;
  kind: "graphics" | "input";
  source: string;
  line: number;
}
export interface MapDeck {
  path: string;
  files: MapDeckFile[];
}

/** Lines `from` to `to` of `path`, both included, belong to `section`. */
export interface MapExtent {
  path: string;
  from: number;
  to: number;
  section: string;
}

export type CheckStatus = "pass" | "attention" | "info" | "unknown";
export interface MapEvidence {
  path: string | null;
  line: number | null;
  text: string;
  exhibit: string | null;
}
export interface MapCheck {
  id: string;
  group: "manuscript" | "results" | "replication";
  title: string;
  status: CheckStatus;
  detail: string;
  evidence: MapEvidence[];
  more: number;
}
export interface ProjectChecks {
  checks: MapCheck[];
  meaning: string;
  checkedAt: string;
}

/** Mirrors `workbench::project::history`. Read from Git; nothing is fetched. */
export interface HistoryFile {
  path: string;
  /** Null for a binary file. */
  added: number | null;
  removed: number | null;
}
export interface HistoryCommit {
  sha: string;
  author: string;
  /** Made under the name or email this repository's Git is set up with. */
  mine: boolean;
  date: string;
  subject: string;
  files: HistoryFile[];
}
export interface HistoryHunk {
  /** The first changed line in the file as it is now. */
  line: number;
  added: number;
  removed: number;
}
export interface HistoryChange extends HistoryFile {
  uncommitted: boolean;
  untracked: boolean;
  /** Who committed to it in the period, newest first. */
  authors: string[];
  hunks: HistoryHunk[];
}
export interface HistorySince {
  /** False when the folder is not in a Git repository. */
  repository: boolean;
  since: string;
  base: string | null;
  you: string | null;
  commits: HistoryCommit[];
  changes: HistoryChange[];
  upstream: string | null;
  /** Commits on `upstream` not merged here, newest first. */
  incoming: HistoryCommit[];
  incomingChanges: HistoryChange[];
  truncated: boolean;
}
export interface HistoryPage {
  repository: boolean;
  commits: HistoryCommit[];
  more: boolean;
}

export interface TableGrid {
  columns: string[];
  rows: { label: string; line: number; cells: string[] }[];
}
export interface EarlierCommit {
  sha: string;
  author: string;
  date: string;
  subject: string;
}
/** A file as it was before its last change, with the copy there now. */
export interface EarlierCopy {
  path: string;
  repository: boolean;
  kind: "text" | "image" | "pdf" | "binary";
  mime: string | null;
  commit: EarlierCommit | null;
  uncommitted: boolean;
  /** Text as it is; images and PDFs in base64. */
  earlier: string | null;
  now: string | null;
  tooLarge: boolean;
  /** The map's readings of this table, newest first. */
  readings: TableGrid[];
}
