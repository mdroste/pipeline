// Static navigation for one manuscript. Offsets use serialized JS strings,
// matching SourceEditor selections. Neither TeX nor code chunks are evaluated.
import { resolveFileLink } from "./fileLinks";

export interface ReferenceSource {
  text: string;
  partial?: boolean;
  draft?: boolean;
}

export interface ReferencePosition {
  path: string;
  start: number;
  end: number;
  line: number;
  scroll?: { top: number; left: number };
}

type Kind = "label" | "citation" | "file" | "quarto";
export interface Reference extends ReferencePosition {
  key: string;
  kind: Kind;
  definition: boolean;
  // The surrounding command is also a target, unless a more precise key wins.
  from: number;
  to: number;
}

export interface ReferenceIndex {
  sources: Map<string, ReferenceSource>;
  occurrences: Reference[];
  warnings: string[];
}

const MAX_FILES = 40;
const MAX_CHARS = 2_000_000;
const MAX_REFERENCES = 20_000;
export const manuscriptPath = /\.(?:tex|bib|qmd|rmd|md)$/i;
export const manuscriptRoot = /\.(?:tex|qmd|rmd|md)$/i;

/** A section may belong to a main document in an ancestor folder.
 * Never guess a root in a different project subfolder or source format. */
export function suggestedRoot(path: string, paths: string[], text = "") {
  const tex = /\.tex$/i.test(path);
  const bib = /\.bib$/i.test(path);
  if (tex && /^\s*\\documentclass\b/m.test(text.slice(0, 8192))) return path;
  if (!tex && !bib && /^---\r?\n/.test(text)) return path;
  const roots = paths.filter(
    (p) =>
      /(?:^|\/)main\.(tex|qmd|rmd|md)$/i.test(p) &&
      (bib || tex === /\.tex$/i.test(p)) &&
      path.startsWith(p.slice(0, p.lastIndexOf("/") + 1)),
  );
  return (
    roots.sort((a, b) => b.lastIndexOf("/") - a.lastIndexOf("/"))[0] ?? path
  );
}

const blank = (s: string) => s.replace(/[^\n\r]/g, " ");

/** Blank each `\iffalse` branch, up to its own `\else` or `\fi`. `\iff` is an
 * arrow, and `\ifthenelse{...}` and its like have no `\fi`. */
function withoutIffalse(text: string) {
  let out = text;
  let from = -1;
  let depth = 0;
  for (const m of text.matchAll(
    /\\(?:(iffalse)|(else|fi)|(?!iff(?![a-zA-Z@]))if[a-zA-Z@]*(?!\{))(?![a-zA-Z@])/g,
  )) {
    const end = m.index + m[0].length;
    if (from < 0) {
      if (m[1]) from = m.index;
      continue;
    }
    if (!m[2]) depth++;
    else if (depth) {
      if (m[2] === "fi") depth--;
    } else {
      out = out.slice(0, from) + blank(text.slice(from, end)) + out.slice(end);
      from = -1;
    }
  }
  return out;
}

/** Blank examples and comments without moving any offsets. */
function visible(text: string, quarto: boolean) {
  if (!quarto) {
    return withoutIffalse(
      text.replace(
        /\\\\|\\%|%[^\n\r]*|\\verb\*?([^a-zA-Z\s])[^\r\n]*?\1|\\begin\{(verbatim\*?|Verbatim|lstlisting|minted|comment)\}[\s\S]*?(?:\\end\{\2\}|$)/g,
        blank,
      ),
    );
  }
  let fence = "";
  return text
    .replace(/<!--[^]*?(?:-->|$)/g, blank)
    .replace(/[^\n\r]+/g, (line) => {
      const marker = /^\s*(`{3,}|~{3,})/.exec(line)?.[1];
      if (fence) {
        if (marker?.startsWith(fence)) fence = "";
        else if (/^\s*#\|\s*label:/.test(line)) return line;
        return blank(line);
      }
      if (marker) {
        fence = marker;
        return blank(line);
      }
      return line.replace(/`[^`]*`/g, blank);
    });
}

function parse(
  path: string,
  source: string,
  root: string,
  limit: number,
  warn: (s: string) => void,
) {
  const quarto = /\.(?:qmd|rmd|md)$/i.test(path);
  const bib = /\.bib$/i.test(path);
  const text = visible(source, quarto);
  const entries: Reference[] = [];
  const add = (
    match: RegExpExecArray,
    raw: string,
    kind: Kind,
    definition = false,
    extension = "",
  ) => {
    let offset = match.index + match[0].lastIndexOf(raw);
    for (const item of raw.split(",")) {
      if (entries.length >= limit) return;
      const name = item.trim().replace(/^["']|["']$/g, "");
      const start = offset + item.indexOf(name);
      offset += item.length + 1;
      if (!name) continue;
      if (/[\\{}#]/.test(name)) {
        warn(`${path} · unresolved ${match[0].slice(0, 120)}`);
        continue;
      }
      let key = name;
      if (kind === "file") {
        const target = /\.[\w]+$/.test(name) ? name : name + extension;
        // TeX opens inputs relative to the main document. Quarto includes
        // are relative to the source in which they appear.
        const link = resolveFileLink(quarto ? path : root, target);
        if (!link || !manuscriptPath.test(link.path)) {
          warn(`${path} · unresolved file ${name}`);
          continue;
        }
        key = link.path;
      }
      entries.push({
        path,
        key,
        kind,
        definition,
        start,
        end: start + name.length,
        from: match.index,
        to: match.index + match[0].length,
        line: 1,
      });
    }
  };
  if (bib) {
    for (const m of text.matchAll(
      /@(?!comment\b|string\b|preamble\b)[a-z]+\s*[{(]\s*([^\s,}]+)\s*,/gi,
    ))
      add(m, m[1], "citation", true);
  } else {
    for (const m of text.matchAll(
      /\\([a-zA-Z]+)\*?\s*(?:\[[^\]]*\]\s*){0,2}\{([^{}]*)\}/g,
    )) {
      const [, command, body] = m;
      if (command === "label") add(m, body, "label", true);
      else if (
        /^(?:ref|eqref|pageref|autoref|cref|vref|nameref|Cref|Vref)$/.test(
          command,
        )
      )
        add(m, body, "label");
      else if (
        /^(?:(?:no|text|auto|paren|foot|smart|super|full)?cite[a-z]*)$/i.test(
          command,
        )
      )
        add(m, body, "citation");
      else if (command === "hyperref") {
        const link = /\\hyperref\[([^\]]+)\]/.exec(m[0]);
        if (link) add(m, link[1], "label");
      } else if (command === "bibitem") add(m, body, "citation", true);
      else if (
        /^(input|include|subfile|bibliography|addbibresource)$/.test(command)
      )
        add(m, body, "file", false, /bib/.test(command) ? ".bib" : ".tex");
      else if (
        command !== "href" &&
        (/(?:ref|cite|label|input|include)$/i.test(command) ||
          /^(?:eq|lem|prop|thm|ass|tab|fig|sec):[^\s]+$/i.test(body))
      )
        warn(`${path} · unresolved ${m[0].slice(0, 120)}`);
    }
    for (const m of text.matchAll(/\\input[ \t]+([^\s{}]+)/g))
      add(m, m[1], "file", false, ".tex");
    if (quarto) {
      for (const m of text.matchAll(
        /\{[^{}\n]*?#([\w:.-]+)[^{}\n]*\}|^\s*#\|\s*label:\s*["']?([\w:.-]+)/gm,
      ))
        add(m, m[1] ?? m[2], "quarto", true);
      for (const m of text.matchAll(/(?<![\w\\])@([\w][\w:.-]*[\w]|\w)/g))
        add(m, m[1], "quarto");
      for (const m of text.matchAll(/\{\{<\s*include\s+([^>]+?)\s*>\}\}/g))
        add(m, m[1], "file");
      for (const m of text.matchAll(/^bibliography:[ \t]*\[?([^\]\r\n]+)/gm))
        add(m, m[1], "file", false, ".bib");
    }
  }
  entries.sort((a, b) => a.start - b.start);
  let line = 1,
    at = 0;
  for (const entry of entries) {
    while (at < entry.start) {
      if (
        source[at] === "\n" ||
        (source[at] === "\r" && source[at + 1] !== "\n")
      )
        line++;
      at++;
    }
    entry.line = line;
  }
  return entries;
}

/** Read only the chosen root, open source and their reachable dependencies.
 * A missing or clipped file makes the result incomplete, even for a unique hit. */
export async function buildReferenceIndex(
  root: string,
  current: string,
  read: (path: string) => Promise<ReferenceSource>,
  cancelled = () => false,
): Promise<ReferenceIndex> {
  const sources = new Map<string, ReferenceSource>();
  const occurrences: Reference[] = [];
  const pending = new Set([current, root]);
  const warnings = new Set<string>();
  const warn = (note: string) => {
    if (warnings.size < 50) warnings.add(note);
    else warnings.add("Additional issues omitted.");
  };
  let remaining = MAX_CHARS;
  for (const path of pending) {
    if (cancelled()) break;
    if (remaining <= 0 || occurrences.length >= MAX_REFERENCES) {
      warn("Manuscript size limit reached.");
      break;
    }
    let file: ReferenceSource;
    try {
      file = await read(path);
    } catch {
      warn(`Could not read ${path}`);
      continue;
    }
    if (cancelled()) break;
    if (file.text.length > remaining)
      file = { ...file, text: file.text.slice(0, remaining), partial: true };
    if (file.partial) warn(`Partial source · ${path}`);
    remaining -= file.text.length;
    sources.set(path, file);
    occurrences.push({
      path,
      key: path,
      kind: "file",
      definition: true,
      start: 0,
      end: 0,
      from: -1,
      to: -1,
      line: 1,
    });
    const entries = parse(
      path,
      file.text,
      root,
      MAX_REFERENCES - occurrences.length,
      warn,
    );
    for (const entry of entries) {
      occurrences.push(entry);
      if (entry.kind !== "file" || pending.has(entry.key)) continue;
      if (pending.size >= MAX_FILES)
        warn(`Only the first ${MAX_FILES} files were checked.`);
      else pending.add(entry.key);
    }
  }
  if (occurrences.length >= MAX_REFERENCES) warn("Reference limit reached.");
  return { sources, occurrences, warnings: [...warnings] };
}

export function referencesAt(
  index: ReferenceIndex,
  path: string,
  offset: number,
) {
  const file = index.occurrences.filter((r) => r.path === path && r.from >= 0);
  const hit =
    file.find((r) => r.start <= offset && offset <= r.end) ??
    file.find((r) => r.from <= offset && offset <= r.to);
  if (!hit) return null;
  const matches = index.occurrences.filter(
    (r) =>
      r.key === hit.key &&
      (r.kind === hit.kind ||
        (r.kind !== "file" &&
          hit.kind !== "file" &&
          (r.kind === "quarto" || hit.kind === "quarto"))),
  );
  return {
    hit,
    definitions: matches.filter((r) => r.definition),
    uses: matches.filter((r) => !r.definition),
  };
}

/** A short source excerpt, expanded to the enclosing display or BibTeX entry
 * when it fits. Always keep the actual match inside the preview. */
export function referencePreview(index: ReferenceIndex, entry: Reference) {
  const source = index.sources.get(entry.path)!.text;
  if (entry.kind === "file" && entry.definition)
    return source.slice(0, 800).split(/\r?\n/).slice(0, 8).join("\n");
  const before = source.slice(Math.max(0, entry.start - 900), entry.start);
  const after = source.slice(entry.start, entry.start + 900);
  if (
    entry.definition &&
    entry.kind === "citation" &&
    /\.bib$/i.test(entry.path)
  ) {
    const tail = source.slice(entry.from, entry.from + 1300);
    return tail.split(/\n\s*@[a-z]+\s*[{(]/i, 1)[0].trim();
  }
  if (entry.definition) {
    // A figure's label often follows a smaller, already closed environment.
    const starts = [...before.matchAll(/\\begin\{([\w*]+)\}|\\\[/g)];
    for (const begin of starts.reverse()) {
      if (begin[1] === "document") break;
      const end = begin[1] ? `\\end{${begin[1]}}` : "\\]";
      const at = after.indexOf(end);
      if (at >= 0 && !before.slice(begin.index).includes(end))
        return before.slice(begin.index) + after.slice(0, at + end.length);
    }
  }
  return (
    before.split(/\r?\n/).slice(-3).join("\n") +
    after.split(/\r?\n/).slice(0, 3).join("\n")
  ).trim();
}
