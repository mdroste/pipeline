/**
 * The one setup layout for every automation type. Setup is a heading with
 * the type and Change type (the page's path leads out); Where, What and
 * Limits as labelled sections, with When for a type that can wait or repeat;
 * and a sticky footer with "Check setup" and, once it has been pressed, what
 * is still missing. The check is a second screen that lists what will run,
 * with "Edit setup" and "Start automation". Each type keeps its own fields,
 * validation, preparation and start command; this module owns only the layout
 * and the words every type shares.
 */
import type { ReactNode, Ref } from "react";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import { Icon } from "../../ui/icons";
import Notice from "../../ui/Notice";
import { confirmDialog } from "../DialogService";
import KeepRunning from "./KeepRunning";
import "./BuilderShell.css";

/** The conversation picker's label in every builder. */
export const PICKER_LABEL = "Project conversation";
const CHECK_TITLE = "Check setup";
/** The start action, here and in a draft's pane. */
export const START_LABEL = "Start automation";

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

/** Discard draft, once the researcher edits, and whether the fields came from
 * an earlier visit. */
export function DraftStatus({
  shown,
  recovered,
  written,
  error,
  disabled = false,
  onDiscard,
}: {
  shown: boolean;
  recovered: boolean;
  /** Whether the draft holds typed instructions, which discarding would lose. */
  written: boolean;
  error: string;
  disabled?: boolean;
  onDiscard: () => void;
}) {
  async function discard() {
    if (
      written &&
      !(await confirmDialog(
        "The instructions you typed for this automation will be lost.",
        {
          title: "Discard this draft?",
          confirmLabel: "Discard draft",
          cancelLabel: "Keep editing",
          destructive: true,
        },
      ))
    )
      return;
    onDiscard();
  }
  return (
    <>
      {shown && (
        <div className="automation-draft-status">
          {recovered && !error && <span>Draft restored from this device.</span>}
          <Button
            size="sm"
            variant="quiet"
            disabled={disabled}
            onClick={() => void discard()}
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

/** The first thing setup still needs, at the footer. Every builder keeps
 * "Check setup" enabled, shows this once it has been pressed, and takes the
 * researcher to the field with `revealField`. */
export function BuilderBlocked({
  id,
  children,
}: {
  /** For the button's and the field's aria-describedby. */
  id: string;
  children: ReactNode;
}) {
  return (
    <Notice id={id} variant="inline" tone="error" role="alert">
      {children}
    </Notice>
  );
}

/** Opens every fold around a field, then focuses it, or the first control in
 * it when it is a group. */
export function revealField(field: HTMLElement | null) {
  for (let around = field; around; around = around.parentElement)
    if (around instanceof HTMLDetailsElement) around.open = true;
  (
    field?.querySelector<HTMLElement>("input, button, select, textarea") ??
    field
  )?.focus();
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
      {error}
    </Notice>
  ) : null;
}

/** The sticky footer: status lines on the left, "Check setup" on the right. */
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
        className="shrink-0"
        type={onReview ? "button" : "submit"}
        disabled={busy || disabled}
        aria-describedby={describedBy}
        onClick={onReview}
      >
        {busy ? (
          "Preparing…"
        ) : (
          <>
            {CHECK_TITLE}
            <Icon name="chevron-right" />
          </>
        )}
      </Button>
    </footer>
  );
}

/** What will run, before anything starts. Children list the type's plan. */
export function ReviewScreen({
  type,
  name,
  headingRef,
  children,
  background,
  onBackgroundSetup,
  error,
  busy,
  startDisabled = false,
  onEdit,
  onStart,
}: {
  /** The type as the Automations list names it, such as "Investigation". */
  type: string;
  name: string;
  headingRef?: Ref<HTMLHeadingElement>;
  children: ReactNode;
  /** Whether Pipeline keeps running with its window closed. */
  background: boolean | null;
  onBackgroundSetup?: () => void;
  error: string;
  busy: boolean;
  startDisabled?: boolean;
  onEdit: () => void;
  onStart: () => void;
}) {
  return (
    <section className="automation-review" aria-label={CHECK_TITLE}>
      <div className="automation-shell-heading">
        <div>
          <h1 className="ui-workspace-title" ref={headingRef} tabIndex={-1}>
            {CHECK_TITLE}
          </h1>
          <p className="ui-muted">
            {name && name !== type ? `${type} · ${name}` : type}
          </p>
        </div>
      </div>
      {children}
      <KeepRunning background={background} onTurnOn={onBackgroundSetup} />
      <BuilderError title="Couldn’t start the automation." error={error} />
      <footer className="automation-builder-footer">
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
    <Facts className="mb-4">
      {rows.map(([label, value]) => (
        <Fact key={label} label={label}>
          {value}
        </Fact>
      ))}
    </Facts>
  );
}
