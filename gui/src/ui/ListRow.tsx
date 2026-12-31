import type { ButtonHTMLAttributes, ReactNode } from "react";
import { dateTimeLabel, relativeTime, type TimeInput } from "../lib/time";
import Tooltip from "./Tooltip";
import WorkStatus from "./WorkStatus";
import "./page.css";

/**
 * One piece of work in a flat list: its name over muted facts on the left, its
 * status over how long ago on the right, a hairline under it. Automations is
 * the reference. Put rows in a .ui-list, and groups under a .ui-list-heading.
 *
 * The row is one button. Buttons can't hold other controls, so a row with
 * `actions` or something to open under its text (`children`) takes a `level`:
 * the name becomes a heading of that level with the button in it, and pressing
 * anywhere else on the row still opens it. Give every row of a list the same
 * form. The rest of the props, such as onClick and aria-label, go to the
 * button.
 */
export default function ListRow({
  title,
  meta,
  line,
  state,
  time,
  value,
  current,
  level,
  actions,
  children,
  ...button
}: {
  title: ReactNode;
  /** The muted line under the name, such as "Investigation · Trade paper". */
  meta?: ReactNode;
  /** What the row has to say for itself: why it waits, or when it starts. */
  line?: ReactNode;
  /** A state in the words of lib/workStatus. */
  state?: string;
  /** Shown as "5 min ago", with the exact date in a tooltip. */
  time?: TimeInput;
  /** What it holds now, such as a setting's value. */
  value?: ReactNode;
  /** Whether the row's own detail is open beside the list. Leave it out where
   *  a row opens a page. */
  current?: boolean;
  level?: 3 | 4;
  actions?: ReactNode;
  children?: ReactNode;
} & Omit<ButtonHTMLAttributes<HTMLButtonElement>, "title" | "className">) {
  const exact = dateTimeLabel(time);
  const Heading = level && (`h${level}` as const);
  const Block = Heading ? "div" : "span";
  const row = {
    className: "ui-list-row ui-row",
    "data-selected": current || undefined,
  };
  const open = (content: ReactNode, look: object) => {
    const control = (
      <button type="button" aria-pressed={current} {...button} {...look}>
        {content}
      </button>
    );
    return exact ? <Tooltip label={exact}>{control}</Tooltip> : control;
  };
  const content = (
    <>
      <Block className="ui-list-row-text">
        {Heading ? (
          <Heading className="ui-list-row-title">{open(title, {})}</Heading>
        ) : (
          <strong className="ui-list-row-title">{title}</strong>
        )}
        {meta && <small className="ui-muted">{meta}</small>}
        {line && <span className="ui-list-row-line">{line}</span>}
        {children && <Block className="ui-list-row-more">{children}</Block>}
      </Block>
      {(state || exact || value) && (
        <Block className="ui-list-row-end">
          {state && <WorkStatus state={state} />}
          {exact && (
            <time className="ui-muted" dateTime={new Date(time!).toISOString()}>
              {relativeTime(time)}
            </time>
          )}
          {value && <span className="ui-muted">{value}</span>}
        </Block>
      )}
      {actions && <Block className="ui-list-row-actions">{actions}</Block>}
    </>
  );
  return Heading ? <div {...row}>{content}</div> : open(content, row);
}
