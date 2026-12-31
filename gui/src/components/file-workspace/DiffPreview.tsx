import { useMemo, useState, type ReactNode } from "react";
import { Button } from "../../ui";
import type { DiffRow as Row } from "../../lib/unifiedDiff";
import { DiffNote, DiffRow } from "./DiffRows";
import { textLines } from "./hunkRows";

const SECTION_CHARACTERS = 12_000;

/** One side of a change: its lines as removed or added rows. Bound the rows
 * even when the diff falls back to a whole file. Only the preview is paged;
 * selection always refers to the complete change. */
export default function DiffPreview({
  text,
  other,
  kind,
  line,
  label,
  margin,
}: {
  text: string;
  /** The other side of the change. */
  other: string;
  kind: "add" | "del";
  /** The line it starts on. */
  line: number;
  label: string;
  margin?: ReactNode;
}) {
  const [page, setPage] = useState(0);
  const start = Math.min(
    page * SECTION_CHARACTERS,
    Math.max(0, text.length - 1),
  );
  const end = Math.min(start + SECTION_CHARACTERS, text.length);
  // Include the other half of a surrogate at a boundary in both neighboring
  // previews, so supplementary characters never display as replacement glyphs.
  const from =
    start > 0 && /[\uDC00-\uDFFF]/.test(text[start]) ? start - 1 : start;
  const to =
    end < text.length && /[\uDC00-\uDFFF]/.test(text[end]) ? end + 1 : end;
  const rows = useMemo(() => {
    const first = line + text.slice(0, from).split("\n").length - 1;
    return textLines(text.slice(from, to)).map((shown, index): Row => {
      const at = first + index;
      return {
        kind,
        text: shown,
        oldLine: kind === "del" ? at : null,
        newLine: kind === "add" ? at : null,
      };
    });
  }, [text, from, to, line, kind]);
  return (
    <>
      {text.length > SECTION_CHARACTERS && (
        <DiffNote>
          <Button
            size="xs"
            variant="quiet"
            aria-label={`${label}: previous preview section`}
            disabled={page === 0}
            onClick={() => setPage(page - 1)}
          >
            Previous section
          </Button>{" "}
          Characters {from + 1}–{to} of {text.length}. Selection includes the
          entire change.{" "}
          <Button
            size="xs"
            variant="quiet"
            aria-label={`${label}: next preview section`}
            disabled={end === text.length}
            onClick={() => setPage(page + 1)}
          >
            Next section
          </Button>
        </DiffNote>
      )}
      {rows.map((row, index) => (
        <DiffRow key={index} row={row} margin={index ? undefined : margin} />
      ))}
      {end === text.length &&
        text &&
        !text.endsWith("\n") &&
        other.endsWith("\n") && (
          <DiffRow
            row={{
              kind: "note",
              text: "No newline at end of file",
              oldLine: null,
              newLine: null,
            }}
          />
        )}
    </>
  );
}
