import { invoke } from "@tauri-apps/api/core";
import { workspaceFileAdapter, type FileAdapter } from "./fileWorkspaceClient";
import type { DocumentType } from "./documentTypes";

export interface OutputCandidate {
  path: string;
  pdf?: string;
  title: string;
  type: DocumentType;
  suggested: boolean;
  known: boolean;
  existingRevision?: string;
}
export interface Discovery {
  root: string;
  rows: OutputCandidate[];
  partial: boolean;
}

const excluded =
  /^(node_modules|vendor|renv|venv|target|__pycache__|_freeze|_extensions|figures?|graphics|images?|references|literature|bibliography|raw_data)$/i;
const archive =
  /(?:^|[\/_. -])(?:archive[d]?|old|backup[s]?|superseded)(?:$|[\/_. -])/i;
const deck =
  /(?:^|[\/_. -])(?:talks?|slides?|seminars?|presentations?|decks?)(?:$|[\/_. -])/i;
const base = (p: string) =>
  p
    .split("/")
    .pop()!
    .replace(/\.[^.]+$/, "");
const parent = (p: string) => p.slice(0, Math.max(0, p.lastIndexOf("/")));
const join = (a: string, b: string) => (a ? a + "/" + b : b);
const cleanTitle = (s: string) =>
  s
    .trim()
    .replace(/^['"]|['"]$/g, "")
    .replace(/\s+/g, " ")
    .trim();

function candidate(path: string, text: string) {
  const ext = path.split(".").pop()!.toLowerCase();
  let title = "";
  let type: DocumentType = deck.test(path) ? "slides" : "paper";
  let suggested = true;
  if (ext === "tex") {
    const tex = text.replace(/(?<!\\)%[^\n]*/g, "");
    const cls = /\\documentclass\s*(?:\[[^\]]*\]\s*)?\{([^}]+)\}/
      .exec(tex)?.[1]
      ?.trim();
    if (!cls || /^(subfiles|standalone)$/i.test(cls)) return null;
    if (/beamer|powerdot|prosper/i.test(cls)) type = "slides";
    title = /\\title\s*(?:\[[^\]]*\]\s*)?\{([^{}\\]+)\}/.exec(tex)?.[1] ?? "";
  } else if (ext === "qmd" || ext === "rmd") {
    const yaml =
      /^\uFEFF?---[ \t]*\r?\n([\s\S]*?)\r?\n(?:---|\.\.\.)(?:\s|$)/.exec(
        text,
      )?.[1];
    if (!yaml || path.split("/").pop()!.startsWith("_")) return null;
    title = /^title:[ \t]*(.+)$/im.exec(yaml)?.[1] ?? "";
    const format =
      /^(?:format|output):([^\n]*(?:\n[ \t]+[^\n]*)*)/im.exec(yaml)?.[1] ?? "";
    if (
      /\b(revealjs|beamer|pptx|ioslides_presentation|slidy_presentation|beamer_presentation|powerpoint_presentation)\b/i.test(
        format,
      )
    )
      type = "slides";
    if (!title && !format) return null;
    if (/^[|>]/.test(title.trim())) title = "";
  } else if (ext === "typ") {
    if (!/#(?:set\s+document|show:|import[^\n]+(?:touying|polylux))/.test(text))
      return null;
    if (/touying|polylux/.test(text)) type = "slides";
  } else if (ext === "pptx") type = "slides";
  else if (ext === "pdf") suggested = false;
  else if (ext === "docx")
    suggested = /paper|manuscript|article|draft/i.test(path);
  else return null;
  if (/appendix|supplement/i.test(base(path)) && type !== "slides")
    type = "appendix";
  const name = base(path);
  const fallback = /^(main|index|slides|talk)$/i.test(name)
    ? parent(path).split("/").pop() || name
    : name;
  return {
    path,
    title: cleanTitle(title) || fallback,
    type,
    suggested: suggested && !archive.test(path),
    known: false,
  } satisfies OutputCandidate;
}

export async function scanOutputs(
  adapter: Pick<FileAdapter, "list" | "read" | "release">,
  root: string,
  known: string[],
  signal?: AbortSignal,
  linkable: Record<
    string,
    { revision: string; title: string; documentType: DocumentType }
  > = {},
): Promise<Discovery> {
  const key = /^[A-Za-z]:|^\\\\/.test(root)
    ? (s: string) => s.toLowerCase()
    : (s: string) => s;
  const rows: OutputCandidate[] = [];
  const declaredPdfs = new Map<string, string>();
  const dirs = [""];
  let partial = false,
    count = 0,
    headers = 0;
  for (let i = 0; i < dirs.length; i++) {
    if (i >= 1000 || count >= 50000) {
      partial = true;
      break;
    }
    signal?.throwIfAborted();
    const listing = await adapter.list!(dirs[i]).catch((error) => {
      if (!dirs[i]) throw error;
      partial = true;
      return null;
    });
    if (!listing) continue;
    partial ||= listing.truncated;
    for (const file of listing.entries) {
      signal?.throwIfAborted();
      if (++count > 50000) {
        partial = true;
        break;
      }
      if (
        file.ignored ||
        file.name.startsWith(".") ||
        file.name.startsWith("~$")
      )
        continue;
      if (file.kind === "folder") {
        if (!excluded.test(file.name)) dirs.push(file.path);
        continue;
      }
      if (
        file.kind !== "file" ||
        !/\.(tex|qmd|rmd|typ|docx|pptx|pdf)$/i.test(file.name)
      )
        continue;
      let text = "";
      if (/\.(tex|qmd|rmd|typ)$/i.test(file.name)) {
        if (++headers > 1200 || file.size > 8 * 1024 * 1024) {
          partial = true;
          continue;
        }
        try {
          const preview = await adapter.read(file.path);
          try {
            text = preview.text?.slice(0, 65536) ?? "";
          } finally {
            if (preview.streamToken) adapter.release?.(preview.streamToken);
          }
        } catch {
          partial = true;
          continue;
        }
      }
      const row = candidate(file.path, text);
      if (row) {
        rows.push(row);
        if (/\.(qmd|rmd)$/i.test(file.path)) {
          const header = text.split(/\r?\n(?:---|\.\.\.)(?:\r?\n|$)/, 1)[0];
          const output = /^output-file:[ \t]*([^\r\n#]+)$/im.exec(header)?.[1];
          const name = output && cleanTitle(output);
          if (
            name &&
            /\.pdf$/i.test(name) &&
            !name.split("/").some((p) => p === ".." || p === "." || !p) &&
            !/[\\:]/.test(name)
          )
            declaredPdfs.set(row.path, key(join(parent(row.path), name)));
        }
      }
    }
  }
  const sources = rows.filter((r) => !r.path.toLowerCase().endsWith(".pdf"));
  const keys = new Map<string, OutputCandidate[]>();
  for (const row of sources) {
    const k =
      declaredPdfs.get(row.path)?.replace(/\.pdf$/i, "") ??
      key(row.path.replace(/\.[^.]+$/, ""));
    keys.set(k, [...(keys.get(k) ?? []), row]);
  }
  const possible = new Map<OutputCandidate, OutputCandidate[]>();
  for (const pdf of rows.filter((r) => r.path.toLowerCase().endsWith(".pdf"))) {
    const dir = parent(pdf.path);
    const exact = keys.get(key(join(dir, base(pdf.path))));
    const match =
      exact ??
      (/^(build|out|_?output)$/i.test(dir.split("/").pop()!)
        ? keys.get(key(join(parent(dir), base(pdf.path))))
        : undefined);
    if (match?.length === 1)
      possible.set(match[0], [...(possible.get(match[0]) ?? []), pdf]);
  }
  const paired = new Set<string>();
  for (const [source, pdfs] of possible) {
    if (pdfs.length === 1) {
      source.pdf = pdfs[0].path;
      paired.add(source.pdf);
    }
  }
  const result = rows.filter((r) => !paired.has(r.path));
  const titleGroups = new Map<string, OutputCandidate[]>();
  for (const row of result) {
    const groupKey = row.type + "\n" + row.title;
    const group = titleGroups.get(groupKey);
    if (group) group.push(row);
    else titleGroups.set(groupKey, [row]);
  }
  for (const group of titleGroups.values()) {
    if (group.length < 2) continue;
    const label = (row: OutputCandidate) =>
      parent(row.path).split("/").pop() || base(row.path);
    const labels = new Map<string, number>();
    for (const row of group)
      labels.set(label(row), (labels.get(label(row)) ?? 0) + 1);
    for (const row of group)
      row.title +=
        " · " + (labels.get(label(row)) === 1 ? label(row) : row.path);
  }
  const knownPaths = new Set(known.map(key));
  const existingByPath = new Map(
    Object.entries(linkable).map(([path, document]) => [key(path), document]),
  );
  for (const r of result) {
    const sourceKnown = knownPaths.has(key(r.path));
    const pdfKnown = Boolean(r.pdf && knownPaths.has(key(r.pdf)));
    const existing = existingByPath.get(
      key(sourceKnown ? r.path : (r.pdf ?? "")),
    );
    if (r.pdf && sourceKnown !== pdfKnown && existing) {
      r.existingRevision = existing.revision;
      r.title = existing.title;
      r.type = existing.documentType;
    } else r.known = sourceKnown || pdfKnown;
  }
  return {
    root,
    rows: result.sort(
      (a, b) =>
        Number(b.suggested) - Number(a.suggested) ||
        Number(a.type === "slides") - Number(b.type === "slides") ||
        a.path.localeCompare(b.path),
    ),
    partial,
  };
}

export async function discoverOutputs(
  workspaceId: string,
  signal?: AbortSignal,
) {
  const index = await invoke<{
    root: string;
    paths: string[];
    linkable: NonNullable<Parameters<typeof scanOutputs>[4]>;
  }>("workbench_output_index", { workspaceId });
  return scanOutputs(
    workspaceFileAdapter({ workspaceId }),
    index.root,
    index.paths,
    signal,
    index.linkable,
  );
}
export function addDiscoveredOutput(
  workspaceId: string,
  root: string,
  row: OutputCandidate,
) {
  return invoke<void>("workbench_add_discovered_output", {
    request: {
      workspaceId,
      root,
      path: row.path,
      pdf: row.pdf ?? null,
      title: row.title.trim(),
      documentType: row.type,
      existingRevision: row.existingRevision ?? null,
    },
  });
}
