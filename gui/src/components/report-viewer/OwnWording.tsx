// The box for the author's own wording of a paragraph, beside what it has to
// keep. It opens on the paragraph as their choices leave it, in LaTeX when there
// is some, and names a choice the text doesn't have. What they type is saved as
// a draft and never lost: not when they cancel or leave, and not when they empty
// the box. Only text they use takes its place.
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { absentChoices, withChoices } from "../../lib/ownWording";
import { useDraftFlush } from "../../hooks/useDraftFlush";
import { currentText, keptIn, type ReadingCard } from "../../lib/reading";
import type { DocumentEdit } from "../../lib/reviewTypes";
import Button from "../../ui/Button";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import { Icon } from "../../ui/icons";
import type { Annotations, Draft } from "../report-workspace/findingNotes";
import { InlineMathText } from "./CompactMarkdown";
import { READING_CARD } from "./readingKeys";

/** The project's LaTeX for a paragraph, or null when it can't be found. */
export type LoadSource = (edit: DocumentEdit) => Promise<string | null>;

/** How long typing has to stop before a draft is saved. */
const SAVE_AFTER_MS = 400;

function KeepList({ keep, text }: { keep: readonly string[]; text: string }) {
  const has = keptIn(text, keep);
  return (
    <div className="own-keep">
      <strong>Keep</strong>
      <ul aria-label="Keep">
        {keep.map((item, index) => (
          <li key={item} data-kept={has[index] || undefined}>
            <span aria-hidden="true" className="own-tick">
              {has[index] && <Icon name="check" size="sm" />}
            </span>
            <span>
              <span className="sr-only">
                {has[index] ? "In your text: " : "Missing: "}
              </span>
              <InlineMathText text={item} verbatim />
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

export default function OwnWording({
  card,
  whole,
  annotations,
  asked,
  ready,
  loadSource,
  onSave,
  onUse,
  onCancel,
  onDrop,
}: {
  card: ReadingCard;
  /** The edit that is the whole paragraph. */
  whole: DocumentEdit;
  annotations: Annotations;
  /** The number of the card whose box they just asked for. The keyboard goes
   *  there once, however often the page is drawn afresh. */
  asked: RefObject<number | null>;
  ready: boolean;
  loadSource?: LoadSource;
  onSave: (draft: Draft) => void;
  onUse: (draft: Draft) => void;
  onCancel: () => void;
  /** Takes back the wording they used before, and keeps it as a draft. */
  onDrop: (draft: Draft) => void;
}) {
  const own = annotations[whole.id];
  const used: Draft | null = own?.text
    ? { text: own.text, source: own.source }
    : null;
  const start = (source?: string | null): Draft =>
    source
      ? { text: withChoices(card, annotations, source), source }
      : { text: currentText(card, annotations) };
  const [box, setBox] = useState<Draft | null>(
    () => own?.draft ?? used ?? (loadSource ? null : start()),
  );
  const field = useRef<HTMLTextAreaElement>(null);
  const waiting = !box;
  useEffect(() => {
    if (!waiting) {
      if (asked.current === card.number) {
        asked.current = null;
        field.current?.focus();
      }
      return;
    }
    let live = true;
    Promise.resolve(loadSource?.(whole))
      .catch(() => null)
      .then((source) => {
        if (live) setBox(start(source));
      });
    return () => {
      live = false;
    };
    // Only when the box opens, or starts again.
  }, [waiting]);

  // What was typed and isn't saved yet. The box can go away with the page
  // before the pause that saves it, and without losing the focus first.
  const pending = useRef<Draft | null>(null);
  const save = useRef(onSave);
  save.current = onSave;
  const flush = () => {
    const draft = pending.current;
    pending.current = null;
    if (draft) save.current(draft);
  };
  useEffect(() => {
    const timer = setTimeout(flush, SAVE_AFTER_MS);
    return () => clearTimeout(timer);
  }, [box]);
  useLayoutEffect(() => flush, []);
  useDraftFlush(() => {
    flush();
    return true;
  });

  if (!box) return <Spinner label="Finding the paragraph in the LaTeX…" />;
  // In LaTeX a citation or a number can be a command, which nobody can look
  // for as the paper prints it.
  const keep = (whole.keep ?? []).filter(
    (item) => !box.source || keptIn(box.source, [item])[0],
  );
  const text = box.text.trim();
  return (
    <>
      <div className="own-wording">
        <TextField
          label={box.source ? "Your own wording, in LaTeX" : "Your own wording"}
          multiline
          rows={Math.min(24, Math.max(6, Math.ceil(box.text.length / 62) + 1))}
          inputClassName={box.source ? "font-mono" : ""}
          value={box.text}
          ref={field}
          onChange={(event) => {
            const next = { ...box, text: event.target.value };
            // An empty box is no draft. What was in it stays saved.
            if (next.text.trim()) pending.current = next;
            else flush();
            setBox(next);
          }}
          onBlur={flush}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            // Back to the card, with the draft as it is.
            event.preventDefault();
            event.stopPropagation();
            event.currentTarget.closest<HTMLElement>(READING_CARD)?.focus();
          }}
        />
        {keep.length > 0 && <KeepList keep={keep} text={box.text} />}
      </div>
      {absentChoices(card, annotations, box.text, box.source).map(
        ({ edit, cut, words, found }) => (
          <p key={edit.id} className="own-absent">
            {found
              ? `${cut ? "Your cut" : "The wording you chose"} isn’t in this text: `
              : `Pipeline couldn’t ${cut ? "make your cut" : "put the wording you chose"} in the LaTeX: `}
            “<InlineMathText text={words} verbatim />”
          </p>
        ),
      )}
      <div className="edit-actions">
        <Button
          size="sm"
          variant="primary"
          disabled={!ready || !text}
          onClick={() => {
            pending.current = null;
            onUse({ ...box, text });
          }}
        >
          Use my wording
        </Button>
        {!text && (
          <Button
            size="sm"
            variant="quiet"
            onClick={() => {
              field.current?.focus();
              if (loadSource) asked.current = card.number;
              setBox(loadSource ? null : start());
            }}
          >
            Start again
          </Button>
        )}
        <Button
          size="sm"
          variant="quiet"
          onClick={() => {
            flush();
            onCancel();
          }}
        >
          Cancel
        </Button>
        {used && own?.status === "accept" && (
          <Button
            size="sm"
            variant="quiet"
            disabled={!ready}
            onClick={() => {
              pending.current = null;
              onDrop(text ? box : (own.draft ?? used));
            }}
          >
            Don’t use my wording
          </Button>
        )}
      </div>
    </>
  );
}
