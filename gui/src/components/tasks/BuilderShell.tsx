/**
 * The one setup layout for every automation type. Setup is a heading with
 * the type and Change type (the page's path leads out); Where, What, When and Limits as labelled
 * sections; and a sticky footer with the draft status and "Review automation
 * →". Review is a second screen that lists what will run, with "Edit setup"
 * and "Start automation". Each type keeps its own fields, validation,
 * preparation and start command; this module owns only the layout and the
 * words every type shares.
 */
import type { ReactNode, Ref } from "react";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import ReportIssueLink from "../ReportIssueLink";
import "./BuilderShell.css";

/** The conversation picker's label in every builder. */
export const PICKER_LABEL = "Project conversation";
const REVIEW_LABEL = "Review automation →";
const START_LABEL = "Start automation";
/** The When section of a type that cannot repeat. */
export const STARTS_ON_START = "Starts when you choose Start automation.";

export function BuilderHeading({
  title,
  headingRef,
  edited,
  dirty,
  onChangeType,
}: {
  /** The automation type, such as "Review and revise". */
  title: string;
  headingRef?: Ref<HTMLHeadingElement>;
  /** A saved edit survives a type change. A failed save or busy builder cannot leave. */
  edited: boolean;
  dirty: boolean;
  onChangeType?: (edited: boolean) => void;
}) {
  return (
    <div className="automation-shell-heading">
      <h1 className="ui-workspace-title" ref={headingRef} tabIndex={-1}>
        {title}
      </h1>
      {onChangeType && (
        <Button size="sm" disabled={dirty} onClick={() => onChangeType(edited)}>
          Change type
        </Button>
      )}
    </div>
  );
}

/** One labelled part of setup: Where, What, When or Limits. */
export function BuilderSection({
  title,
  children,
}: {
  title: "Where" | "What" | "When" | "Limits";
  children: ReactNode;
}) {
  return (
    <section className="automation-step" aria-label={title}>
      <h3 className="automation-step-title">{title}</h3>
      <div className="automation-step-body">{children}</div>
    </section>
  );
}

/** "Draft saved on this device" with Discard, once the researcher edits. */
export function DraftStatus({
  shown,
  recovered,
  error,
  disabled = false,
  onDiscard,
}: {
  shown: boolean;
  recovered: boolean;
  error: string;
  disabled?: boolean;
  onDiscard: () => void;
}) {
  return (
    <>
      {shown && (
        <div className="automation-draft-status">
          {!error && (
            <span>
              {recovered
                ? "Draft restored from this device."
                : "Draft saved on this device."}
            </span>
          )}
          <Button
            size="sm"
            variant="quiet"
            disabled={disabled}
            onClick={onDiscard}
          >
            Discard draft
          </Button>
        </div>
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
    </>
  );
}

/** A failure the researcher can report, opening with "Couldn't …". */
export function BuilderError({
  title,
  error,
}: {
  title: string;
  error: string;
}) {
  return error ? (
    <Notice tone="error" role="alert" title={title}>
      {error} <ReportIssueLink />
    </Notice>
  ) : null;
}

/** The sticky footer: status lines on the left, "Review automation →". */
export function BuilderFooter({
  children,
  busy,
  disabled = false,
  describedBy,
  onReview,
}: {
  children?: ReactNode;
  busy: boolean;
  disabled?: boolean;
  describedBy?: string;
  /** Without a handler the button submits the builder's form. */
  onReview?: () => void;
}) {
  return (
    <footer className="automation-builder-footer">
      <div className="automation-builder-status">{children}</div>
      <Button
        variant="primary"
        type={onReview ? "button" : "submit"}
        disabled={busy || disabled}
        aria-describedby={describedBy}
        onClick={onReview}
      >
        {busy ? "Preparing…" : REVIEW_LABEL}
      </Button>
    </footer>
  );
}

/** What will run, before anything starts. Children list the type's plan. */
export function ReviewScreen({
  type,
  headingRef,
  children,
  note,
  error,
  busy,
  startDisabled = false,
  onEdit,
  onStart,
}: {
  type: string;
  headingRef?: Ref<HTMLHeadingElement>;
  children: ReactNode;
  /** One line on what starting does, above the buttons. */
  note?: ReactNode;
  error: string;
  busy: boolean;
  startDisabled?: boolean;
  onEdit: () => void;
  onStart: () => void;
}) {
  return (
    <section className="automation-review" aria-label="Review automation">
      <div className="automation-shell-heading">
        <div>
          <h1 className="ui-workspace-title" ref={headingRef} tabIndex={-1}>
            Review automation
          </h1>
          <p className="task-muted">{type}</p>
        </div>
      </div>
      {children}
      <BuilderError title="Couldn't start the automation." error={error} />
      <footer className="automation-builder-footer">
        <div className="automation-builder-status">
          {note && <p className="task-muted">{note}</p>}
        </div>
        <div className="automation-heading-actions">
          <Button disabled={busy} onClick={onEdit}>
            Edit setup
          </Button>
          <Button
            variant="primary"
            disabled={busy || startDisabled}
            onClick={onStart}
          >
            {busy ? "Starting…" : START_LABEL}
          </Button>
        </div>
      </footer>
    </section>
  );
}

/** Rows of a review: label, then what it will be. */
export function ReviewFacts({
  rows,
}: {
  rows: [label: string, value: ReactNode][];
}) {
  return (
    <dl className="automation-review-facts">
      {rows.map(([label, value]) => (
        <div key={label}>
          <dt>{label}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}
