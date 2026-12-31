import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { useEffect, useId, useRef, type ReactNode } from "react";
import { createPortal } from "react-dom";
import useModalDialog from "../../hooks/useModalDialog";
import IconButton from "../../ui/IconButton";
import Notice from "../../ui/Notice";
import { Icon } from "../../ui/icons";
import "./OverviewDialog.css";

/**
 * An Overview context panel. It draws the shared ui/Dialog frame (the
 * .ui-dialog-* classes on the dialog layer) but, unlike ui/Dialog, stays in
 * the page while closed so local drafts survive; a closed panel is hidden and
 * never traps focus. Inside the project tutorial the panel is a plain group,
 * because the tutorial owns focus and background isolation.
 *
 * `description` and `footer` are the dialog's own: a line under the title, and
 * its actions, Cancel before the primary one. `busy` disables the footer with
 * the body; work that can be stopped from the footer doesn't pass it.
 */
export default function OverviewDialog({
  title,
  description,
  footer,
  open,
  onClose,
  children,
  error,
  onDismissError,
  busy = false,
}: {
  title: string;
  description?: ReactNode;
  footer?: ReactNode;
  open: boolean;
  onClose: () => void;
  children: ReactNode;
  error?: string | null;
  onDismissError?: () => void;
  busy?: boolean;
}) {
  const { embeddedDialogs } = useProjectEnvironment();
  const heading = useId();
  const about = useId();
  const visited = useRef(false);
  const dialog = useModalDialog<HTMLDivElement>(
    onClose,
    open && !embeddedDialogs,
    true,
  );
  useEffect(() => {
    if (open)
      dialog.current?.querySelector<HTMLButtonElement>("button")?.focus();
  }, [open, title, dialog]);
  if (open) visited.current = true;
  if (!visited.current) return null;
  // A closed panel stays in the page for its drafts. It must not read as an
  // open modal to the checks that look for one (shortcuts, background sync).
  const modal = open && !embeddedDialogs;
  const content = (
    <div
      hidden={!open}
      role="presentation"
      className={`ui-dialog-backdrop ${open ? "" : "hidden"}`}
    >
      <div
        ref={dialog}
        role={embeddedDialogs ? "group" : open ? "dialog" : undefined}
        aria-modal={modal ? true : undefined}
        aria-labelledby={heading}
        aria-describedby={description ? about : undefined}
        tabIndex={-1}
        className="ui-overlay-frame ui-dialog ui-dialog--lg overview-dialog animate-ui-pop"
      >
        <header className="ui-dialog-header ui-dialog-header--closable">
          <h2 id={heading} className="ui-dialog-title">
            {title}
          </h2>
          {description && (
            <div id={about} className="ui-dialog-description">
              {description}
            </div>
          )}
        </header>
        {error && (
          <div className="shrink-0 px-4 pt-3">
            <Notice tone="error" role="alert" onDismiss={onDismissError}>
              {error}
            </Notice>
          </div>
        )}
        <div className="ui-dialog-body">
          <fieldset disabled={busy} aria-busy={busy} className="min-w-0">
            {children}
          </fieldset>
        </div>
        {footer && (
          <fieldset disabled={busy} className="ui-dialog-footer">
            {footer}
          </fieldset>
        )}
        <IconButton
          label="Close panel"
          tooltip={null}
          onClick={onClose}
          className="ui-dialog-close"
        >
          <Icon name="close" />
        </IconButton>
      </div>
    </div>
  );
  return embeddedDialogs ? content : createPortal(content, document.body);
}

export function OverviewPane({
  open,
  children,
}: {
  open: boolean;
  children: ReactNode;
}) {
  const visited = useRef(false);
  if (open) visited.current = true;
  return visited.current ? <div hidden={!open}>{children}</div> : null;
}
