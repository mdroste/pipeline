import { deckFrames, type DeckFrame } from "./deckVariant";
import type { EditorFile } from "./studioClient";

const PREFIX = "% Pipeline talk frames v1 ";
interface Origin {
  key: string;
  hash: string;
}
interface Manifest {
  parent: string;
  frames: Origin[];
}

function key(source: string, frame: DeckFrame) {
  const first = source.slice(frame.start, frame.end).split("\n", 1)[0];
  const label = /(?:\[|,)\s*label=([\w:.-]+)/.exec(first)?.[1];
  if (label) return "label:" + label;
  return /^Frame \d+$/.test(frame.title) ? "" : "title:" + frame.title;
}

async function digest(text: string) {
  const bytes = await crypto.subtle.digest(
    "SHA-256",
    new TextEncoder().encode(text),
  );
  return Array.from(new Uint8Array(bytes), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
}

function manifestLine(text: string) {
  // Only the final line belongs to Pipeline. Earlier comments belong to the author.
  return text.trimEnd().split("\n").at(-1)?.trimEnd() ?? "";
}

export function deckParent(
  source: EditorFile,
): { path: string; manifest: Manifest } | null {
  const line = manifestLine(source.content);
  if (!line.startsWith(PREFIX)) return null;
  try {
    const m: Manifest = JSON.parse(line.slice(PREFIX.length));
    if (
      typeof m.parent !== "string" ||
      /[\\/:<>"|?*\x00-\x1f]/.test(m.parent) ||
      !/\.tex$/i.test(m.parent) ||
      !Array.isArray(m.frames) ||
      !m.frames.every(
        (f) => typeof f?.key === "string" && /^[a-f0-9]{64}$/.test(f.hash),
      )
    )
      return null;
    const path =
      source.path.slice(0, source.path.lastIndexOf("/") + 1) + m.parent;
    return path === source.path ? null : { path, manifest: m };
  } catch {
    return null;
  }
}

function withManifest(content: string, manifest: Manifest) {
  const prev = manifestLine(content);
  const body = prev.startsWith(PREFIX)
    ? content.slice(0, content.lastIndexOf(prev))
    : content;
  const nl = body.includes("\r\n") ? "\r\n" : "\n";
  return (
    body +
    (body.endsWith("\n") ? "" : nl) +
    PREFIX +
    JSON.stringify(manifest) +
    nl
  );
}

/** Portable TeX with a trailing comment identifying the exact copied frames. */
export async function recordOrigins(
  content: string,
  source: EditorFile,
  selected: DeckFrame[],
) {
  const frames = await Promise.all(
    selected.map(async (f) => ({
      key: key(source.content, f),
      hash: await digest(source.content.slice(f.start, f.end)),
    })),
  );
  return withManifest(content, {
    parent: source.path.split("/").pop()!,
    frames,
  });
}

export interface FrameUpdate {
  origin: number;
  title: string;
  slot: DeckFrame;
  before: string;
  after: string;
  hash: string;
}
export async function compareFrames(local: EditorFile, parent: EditorFile) {
  const origin = deckParent(local);
  if (!origin || origin.path !== parent.path)
    throw new Error("The parent deck does not match this variant.");
  const current = deckFrames(local.content);
  const hashes = await Promise.all(
    current.map((f) => digest(local.content.slice(f.start, f.end))),
  );
  const parentFrames = deckFrames(parent.content);
  const updates: FrameUpdate[] = [];
  const conflicts: string[] = [];
  for (const [index, entry] of origin.manifest.frames.entries()) {
    const spots = current.filter((_, i) => hashes[i] === entry.hash);
    const matches = parentFrames.filter(
      (f) => key(parent.content, f) === entry.key,
    );
    if (
      !entry.key ||
      spots.length !== 1 ||
      matches.length !== 1 ||
      origin.manifest.frames.filter(
        (f) => f.hash === entry.hash || f.key === entry.key,
      ).length !== 1
    ) {
      conflicts.push(
        entry.key.replace(/^(title|label):/, "") || "Untitled frame",
      );
      continue;
    }
    const slot = spots[0];
    const before = local.content.slice(slot.start, slot.end);
    const after = parent.content.slice(matches[0].start, matches[0].end);
    if (before !== after)
      updates.push({
        origin: index,
        title: slot.title,
        slot,
        before,
        after,
        hash: await digest(after),
      });
  }
  return { updates, conflicts };
}

export function updateFrames(local: EditorFile, updates: FrameUpdate[]) {
  const origin = deckParent(local);
  if (!origin) throw new Error("This variant has no parent deck.");
  let content = local.content;
  for (const update of [...updates].sort(
    (a, b) => b.slot.start - a.slot.start,
  )) {
    if (content.slice(update.slot.start, update.slot.end) !== update.before)
      throw new Error("The frame changed. Preview it again.");
    content =
      content.slice(0, update.slot.start) +
      update.after +
      content.slice(update.slot.end);
    origin.manifest.frames[update.origin].hash = update.hash;
  }
  return withManifest(content, origin.manifest);
}
