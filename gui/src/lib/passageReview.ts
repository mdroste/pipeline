import { invoke } from "@tauri-apps/api/core";
import {
  studioClient,
  type EditorFile,
  type BuildReceipt,
} from "./studioClient";

export interface SourceAnchor {
  quote: string;
  start: number;
  end: number;
  line: number;
  before: string;
  after: string;
}
export interface PageAnchor {
  page: number;
  quote: string;
  region: [number, number, number, number] | null;
  point?: { x: number; y: number };
}
export type PassageAnchor = SourceAnchor | PageAnchor;
export interface Comment {
  replacement?: string | null;
  id: string;
  anchor: PassageAnchor;
  body: string;
  /** Made on an earlier PDF of the same document. */
  earlier?: boolean;
}
export interface ReviewDocument {
  workspaceId: string;
  key: string;
  title: string;
}
export function capturedPdfHash(manifest: Record<string, unknown>) {
  const first = Array.isArray(manifest?.files) ? manifest.files[0] : null;
  return typeof first?.contentHash === "string" ? first.contentHash : undefined;
}
export const sourceKey = (path: string, checkpoint?: string | null) =>
  "source:" + JSON.stringify([checkpoint ?? null, path]);
export function sourceLineEndings(source: string, replacement: string) {
  const separator = source.match(/\r\n|\r|\n/)?.[0] ?? "\n";
  return replacement.replace(/\r\n|\r|\n/g, separator);
}
export function sourceAnchor(
  text: string,
  start: number,
  end: number,
): SourceAnchor {
  return {
    start,
    end,
    quote: text.slice(start, end),
    line: text.slice(0, start).split(/\r\n|\r|\n/).length,
    before: text.slice(Math.max(0, start - 48), start),
    after: text.slice(end, end + 48),
  };
}

// Keep the original surrounding characters as a witness when the text occurs twice.
export function locatePassage(text: string, a: SourceAnchor): number | null {
  if (!a.quote) return null;
  let only = -1,
    witnessed = -1,
    count = 0,
    witnesses = 0;
  for (
    let at = text.indexOf(a.quote);
    at >= 0;
    at = text.indexOf(a.quote, at + 1)
  ) {
    only = at;
    count++;
    if (
      (a.before || a.after) &&
      text.slice(Math.max(0, at - a.before.length), at) === a.before &&
      text.slice(at + a.quote.length, at + a.quote.length + a.after.length) ===
        a.after
    ) {
      witnessed = at;
      witnesses++;
    }
  }
  return count === 1 ? only : witnesses === 1 ? witnessed : null;
}
export const reviewClient = {
  list: (d: ReviewDocument) =>
    invoke<Comment[]>("workbench_passage_comments", {
      workspaceId: d.workspaceId,
      documentKey: d.key,
    }),
  add: (
    d: ReviewDocument,
    anchor: PassageAnchor,
    body: string,
    replacement: string | null = null,
  ) =>
    invoke<void>("workbench_add_passage_comment", {
      workspaceId: d.workspaceId,
      documentKey: d.key,
      id: crypto.randomUUID(),
      replacement,
      anchor,
      body,
    }),
  suggest: (passage: string, guidance: string) =>
    invoke<string>("workbench_propose_passage_revision", { passage, guidance }),
  build: (
    workspaceId: string,
    revisionId: string | null,
    pdfHash: string | null,
    executionId: string | null = null,
  ) =>
    invoke<BuildReceipt | null>("workbench_passage_build", {
      workspaceId,
      revisionId,
      pdfHash,
      executionId,
    }),
};
export interface ReviewBuffer {
  path: string;
  checkpoint: string | null;
  text: string;
  apply: (text: string) => void;
}
export interface MappedPassage {
  source: EditorFile;
  anchor: SourceAnchor;
  method: "SyncTeX" | "Text match" | "Current source text";
}
const letters = (text: string) => text.replace(/[\s\u00ad-]+/gu, "");

/** The passage on the page that has its words now, looking outward from the
 *  page it was on. Unchanged when no page has them. */
export async function findOnPages(
  anchor: PageAnchor,
  pages: number,
  read: (page: number) => Promise<string>,
): Promise<PageAnchor> {
  const start = Math.min(anchor.page, pages);
  const quote = letters(anchor.quote);
  if (quote)
    for (let away = 0; away < pages; away += 1)
      for (const page of new Set([start + away, start - away]))
        if (
          page >= 1 &&
          page <= pages &&
          letters(await read(page)).includes(quote)
        )
          return { ...anchor, page };
  return { ...anchor, page: start };
}
export function quoteRanges(content: string, quote: string) {
  const terms = quote.trim().split(/\s+/u);
  if (quote.trim().length < 4 || quote.length > 16000) return [];
  const pattern = terms
    .map((t) => t.replace(/[.*+?^\x24{}()|[\]\\]/g, "\\$&"))
    .join("\\s+");
  const found: SourceAnchor[] = [];
  for (const match of content.matchAll(new RegExp(pattern, "gu"))) {
    if (found.length >= 50)
      throw new Error(
        "This phrase occurs over 50 times. Select a longer passage.",
      );
    found.push(
      sourceAnchor(content, match.index!, match.index! + match[0].length),
    );
  }
  return found;
}
export async function mapPdfPassage(
  ws: string,
  build: BuildReceipt,
  anchor: PageAnchor,
): Promise<MappedPassage[]> {
  const scope = build.sourceScope;
  if (!scope)
    throw new Error(
      "This build did not record its source folder. Rebuild the document to link passages.",
    );
  const prefix = scope.directory ? scope.directory + "/" : "";
  const files =
    (
      build.sourceManifest as {
        files?: { path: string; contentHash: string }[];
      } | null
    )?.files ?? [];
  let candidates: Awaited<ReturnType<typeof studioClient.sync>>["candidates"] =
    [];
  if (anchor.point && build.mappingArtifactId) {
    try {
      candidates = (
        await studioClient.sync(ws, build.executionId, {
          page: anchor.page,
          ...anchor.point,
        })
      ).candidates;
    } catch (error) {
      if (!anchor.quote.trim()) throw error;
    }
  }
  const results: MappedPassage[] = [];
  const seen = new Set<string>();
  for (const f of files.filter((f) =>
    /\.(tex|qmd|rmd|md|typ)$/i.test(f.path),
  )) {
    const mapped = candidates.filter((c) => c.sourcePath === f.path && c.line);
    if (!mapped.length && !anchor.quote.trim()) continue;
    let file: EditorFile;
    try {
      file = await studioClient.editor(ws, prefix + f.path, scope.checkpointId);
    } catch (error) {
      if (mapped.length) throw error;
      continue;
    }
    if (file.hash !== f.contentHash) continue;
    const matches = quoteRanges(file.content, anchor.quote);
    const append = (a: SourceAnchor, method: MappedPassage["method"]) => {
      const key = JSON.stringify([file.path, a.start, a.end]);
      if (!seen.has(key) && a.quote.trim()) {
        seen.add(key);
        results.push({ source: file, anchor: a, method });
      }
    };
    if (mapped.length) {
      const lines = file.content.match(/[^\r\n]*(?:\r\n|\r|\n|$)/g) ?? [];
      for (const c of mapped) {
        const line = c.line!;
        if (line < 1 || line > lines.length) continue;
        const near = matches.filter(
          (m) =>
            m.line <= line &&
            m.line + m.quote.split(/\r\n|\r|\n/).length > line,
        );
        if (near.length) near.forEach((m) => append(m, "SyncTeX"));
        else {
          const start = lines
            .slice(0, line - 1)
            .reduce((n, s) => n + s.length, 0);
          append(
            sourceAnchor(
              file.content,
              start,
              start + lines[line - 1].replace(/[\r\n]+$/, "").length,
            ),
            "SyncTeX",
          );
        }
      }
    } else matches.forEach((m) => append(m, "Text match"));
  }
  return results.sort(
    (a, b) => Number(b.method === "SyncTeX") - Number(a.method === "SyncTeX"),
  );
}
export function revisionChecks(before: string, after: string): string[] {
  const tokens = (s: string, re: RegExp) =>
    JSON.stringify((s.match(re) ?? []).sort());
  return (
    [
      ["numbers", /[-+−]?\d+(?:[.,]\d+)*(?:%|\\%)?/g],
      [
        "citations or references",
        /\\(?:[a-zA-Z]*cite[a-zA-Z]*|ref|eqref|label)\*?(?:\[[^\]]*\])*\{[^}]*\}|@[\w:.-]+/g,
      ],
      [
        "qualifiers",
        /\b(?:may|might|could|suggests?|unlikely|likely|never|not|only|approximately)\b/gi,
      ],
    ] as [string, RegExp][]
  )
    .filter(([, re]) => tokens(before, re) !== tokens(after, re))
    .map(([label]) => label);
}

// Revision suggestions can reuse citation keys present in the source document.
// Adding a new reference still goes through the bibliography-aware citation editor.
export function newCitations(source: string, replacement: string): string[] {
  const keys = (s: string) => {
    const found = new Set<string>();
    for (const m of s.matchAll(
      /\\(?:[a-z]*cite[a-z]*|autocite|parencite)\*?(?:\s*\[[^\]]*\])*\s*\{([^}]*)\}/gi,
    ))
      for (const key of m[1].split(",")) found.add(key.trim());
    for (const m of s.matchAll(/(?:^|[\s[;(~-])@([\w][\w:./-]*)/g))
      found.add(m[1].replace(/\.+$/, ""));
    return found;
  };
  const known = keys(source);
  return [...keys(replacement)].filter((k) => !known.has(k));
}
