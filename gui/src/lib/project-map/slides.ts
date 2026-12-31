// Slides in step: each deck's figures and tables held against the paper's.

import {
  exhibitName,
  fileName,
  isBehind,
  STATE_LABEL,
  type MapTone,
} from "./derive";
import type { MapDeck, MapExhibit, ProjectMap } from "./types";

export interface DeckRow {
  path: string;
  source: string;
  line: number;
  tone: MapTone;
  text: string;
  exhibit?: MapExhibit;
}
export interface DeckReport {
  deck: MapDeck;
  rows: DeckRow[];
  /** Rows that need a look. */
  attention: number;
}

const stem = (path: string) =>
  fileName(path)
    .replace(/\.[^.]+$/, "")
    .toLowerCase();

/** A path without a graphics format: `wage.png` and `wage.pdf` hold one figure. */
const figureOf = (path: string) =>
  path.replace(/\.(pdf|png|jpe?g|eps|svg)$/i, "").toLowerCase();

/** `_v2`, `-old`, ` final copy`, `_2026-12-01`, ` (1)`. */
const VERSION =
  /^(?:[-_ .]*\(\d+\)|[-_ .]+(?:v?\d+[a-z]?|old|new|final|copy))+$/;
/** `fig1_v2` and `fig1_old` are versions of `fig1`; `fig1_by_age` is not. */
const versionOf = (a: string, b: string) => {
  const [short, long] = a.length <= b.length ? [a, b] : [b, a];
  return (
    short.length >= 3 &&
    long !== short &&
    long.startsWith(short) &&
    VERSION.test(long.slice(short.length))
  );
};

export function deckReports(map: ProjectMap): DeckReport[] {
  const byFile = new Map<string, MapExhibit>();
  const byFigure = new Map<string, MapExhibit>();
  for (const exhibit of map.exhibits)
    for (const file of exhibit.files) {
      byFile.set(file.path, exhibit);
      byFigure.set(figureOf(file.path), exhibit);
    }
  return (map.decks ?? []).map((deck) => {
    const rows: DeckRow[] = [];
    for (const file of deck.files) {
      const place = { path: file.path, source: file.source, line: file.line };
      const exhibit =
        byFile.get(file.path) ??
        (file.kind === "graphics" && file.exists
          ? byFigure.get(figureOf(file.path))
          : undefined);
      if (exhibit) {
        rows.push({
          ...place,
          exhibit,
          tone: isBehind(exhibit) ? "attention" : "ok",
          text: isBehind(exhibit)
            ? `Shows ${exhibitName(exhibit)}, which is ${STATE_LABEL[exhibit.state.state].toLowerCase()}`
            : `Shows ${exhibitName(exhibit)}, as the paper does`,
        });
        continue;
      }
      if (file.kind !== "graphics") continue;
      if (!file.exists) {
        rows.push({
          ...place,
          tone: "error",
          text: `Shows ${file.path}, which is not in the folder`,
        });
        continue;
      }
      const sibling = [...byFile.entries()].find(([path]) =>
        versionOf(stem(path), stem(file.path)),
      );
      rows.push(
        sibling
          ? {
              ...place,
              exhibit: sibling[1],
              tone: "attention",
              text: `Shows ${file.path}, but the paper’s ${exhibitName(sibling[1])} uses ${sibling[0]}`,
            }
          : {
              ...place,
              tone: "idle",
              text: `Shows ${file.path}, which the paper does not`,
            },
      );
    }
    return {
      deck,
      rows,
      attention: rows.filter(
        (row) => row.tone === "attention" || row.tone === "error",
      ).length,
    };
  });
}
