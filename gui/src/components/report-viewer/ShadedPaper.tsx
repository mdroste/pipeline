// The paper's own text with some of its passages marked in place, for the
// Pangram Check and the reading of a Deslopify review. Its host says how a
// passage is marked and what a click on one opens. A click needs a pointer, so
// a button before each passage names it and opens the same for the keyboard and
// a screen reader.
import { Fragment, memo } from "react";
import { InlineMathText } from "./CompactMarkdown";
import type { OpenPassage } from "./EditsReader";
import "./shadedPaper.css";

export interface PaperParagraph {
  /** The main section, and the nearest heading. */
  chapter?: string;
  section?: string;
  page?: number;
  footnote?: boolean;
  /** What another reader says of the whole paragraph. */
  second?: string;
  /** Its text, with the number of the passage each piece belongs to. */
  pieces: { text: string; segment?: number }[];
}

/** The button that opens the passage with this id. */
export const openerId = (passage: string) => `${passage}-open`;

export default memo(function ShadedPaper({
  paragraphs,
  mark,
  current,
  passageId,
  sectionId,
  onPassage,
  onOpen,
}: {
  paragraphs: readonly PaperParagraph[];
  /** How a passage looks, or null for one that isn't marked. */
  mark: (segment: number) => {
    className: string;
    title: string;
    /** What its button is called, when that isn't the title. */
    label?: string;
  } | null;
  /** The passage whose details are open. */
  current: number | null;
  passageId: (segment: number) => string;
  /** The heading that opens the paper's nth main section. */
  sectionId: (index: number) => string;
  /** `at` is where the pointer was, or null without one. */
  onPassage: (segment: number, at: { x: number; y: number } | null) => void;
  onOpen?: OpenPassage;
}) {
  let chapter = -1;
  let heading = "";
  const started = new Set<number>();
  return paragraphs.map((paragraph, index) => {
    const opens =
      index === 0 || paragraphs[index - 1].chapter !== paragraph.chapter;
    if (opens) chapter += 1;
    const title = paragraph.section || paragraph.chapter || "";
    const titled = !!title && (opens || title !== heading);
    heading = title;
    return (
      <Fragment key={index}>
        {(titled || opens) && (
          <h2
            id={opens ? sectionId(chapter) : undefined}
            tabIndex={-1}
            className={opens ? "paper-chapter" : "paper-section"}
          >
            <span>{title}</span>
            {paragraph.page && onOpen && (
              <button
                type="button"
                className="edit-place"
                onClick={() =>
                  onOpen({
                    page: paragraph.page,
                    quote: paragraph.pieces[0]?.text ?? "",
                  })
                }
              >
                p. {paragraph.page}
              </button>
            )}
          </h2>
        )}
        <p className={paragraph.footnote ? "paper-footnote" : undefined}>
          {paragraph.pieces.map(({ text, segment }, at) => {
            const look = segment === undefined ? null : mark(segment);
            const content = <InlineMathText text={text} verbatim />;
            // A formula's renderer drops the spaces around a passage. They
            // belong to neither passage, so they stay outside the mark.
            const before = /^\s/.test(text) && " ";
            const after = /\s$/.test(text) && " ";
            if (segment === undefined || !look)
              return (
                <Fragment key={at}>
                  {before}
                  {content}
                  {after}
                </Fragment>
              );
            const first = !started.has(segment);
            started.add(segment);
            return (
              <Fragment key={at}>
                {before}
                {first && (
                  <button
                    type="button"
                    id={openerId(passageId(segment))}
                    className="sr-only paper-open"
                    aria-label={look.label ?? look.title}
                    onClick={() => onPassage(segment, null)}
                  />
                )}
                <mark
                  id={first ? passageId(segment) : undefined}
                  className={`paper-passage ${look.className}`}
                  data-current={segment === current || undefined}
                  title={look.title}
                  onClick={(event) => {
                    // Selecting text to copy isn't a click on the passage.
                    if (window.getSelection()?.toString()) return;
                    onPassage(segment, { x: event.clientX, y: event.clientY });
                  }}
                >
                  {content}
                </mark>
                {after}
              </Fragment>
            );
          })}
          {paragraph.second && (
            <span className="paper-second">{paragraph.second}</span>
          )}
        </p>
      </Fragment>
    );
  });
});
