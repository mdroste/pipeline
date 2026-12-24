// A report's saved decisions, for a tab that shows them but doesn't change
// them. Tabs stay mounted while hidden, so it reads again whenever `ref` comes
// back on screen.
import { useEffect, useState, type RefObject } from "react";
import { parseNotes, readNotes, type Annotations } from "./findingNotes";

/** The tab that takes a decision saves it after a pause (useFindingNotes). One
 *  taken just before switching tabs is in the second reading. */
const SAVED_AFTER = 1_000;

/** Nothing until they are read, and without a saved report. The Edits tab says
 *  so when they can't be read. */
export default function useSavedNotes(
  runId: string | null,
  ref: RefObject<HTMLElement | null>,
): Annotations {
  const [notes, setNotes] = useState<Annotations>({});
  useEffect(() => {
    const element = ref.current;
    if (!runId || !element) return;
    let current = true;
    let again: ReturnType<typeof setTimeout> | undefined;
    const read = () =>
      readNotes(runId)
        .then(({ text }) => {
          if (current) setNotes(parseNotes(text));
        })
        .catch(() => undefined);
    const shown = () => {
      void read();
      clearTimeout(again);
      again = setTimeout(() => void read(), SAVED_AFTER);
    };
    shown();
    const observer =
      typeof IntersectionObserver === "undefined"
        ? undefined
        : new IntersectionObserver((entries) => {
            if (entries.some((entry) => entry.isIntersecting)) shown();
          });
    observer?.observe(element);
    return () => {
      current = false;
      clearTimeout(again);
      observer?.disconnect();
    };
  }, [runId, ref]);
  return notes;
}
