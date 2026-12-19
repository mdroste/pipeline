import { useId, type FormEvent, type ReactNode, type RefObject } from "react";
import { createPortal } from "react-dom";
import useModalDialog from "../hooks/useModalDialog";
import IconButton from "./IconButton";
import { Icon } from "./icons";

export type DialogSize = "sm" | "md" | "lg" | "xl";

export interface DialogProps {
  open: boolean;
  onClose: () => void;
  title: ReactNode;
  /** One or two sentences under the title; it becomes the description. */
  description?: ReactNode;
  /** Actions in reading order, Cancel before the primary action, so the
   *  primary action sits at the right. A note can lead with "mr-auto". */
  footer?: ReactNode;
  /** sm 30rem, md 36rem, lg 48rem, xl 64rem; never wider than the window. */
  size?: DialogSize;
  /** Fixed controls under the title, such as tabs or a search field. They
   *  stay in place while the body scrolls. */
  toolbar?: ReactNode;
  children?: ReactNode;
  /** Show the close button at the top right. By default it appears only
   *  when there is no footer, whose Cancel or Done already closes. */
  closeButton?: boolean;
  /** Accessible name of the close button. */
  closeLabel?: string;
  /** False while work must finish first: Escape, the backdrop and the close
   *  button then leave the dialog open. */
  dismissible?: boolean;
  /** Close on a press that starts on the backdrop. Off by default, so a
   *  stray press never discards what the researcher typed. */
  closeOnBackdrop?: boolean;
  /** Make the rest of the window inert while the dialog is open. */
  inertBackground?: boolean;
  /** Render the frame as a form, so a submit button in the footer submits. */
  onSubmit?: (event: FormEvent<HTMLFormElement>) => void;
  /** Extra classes for the scrolling body, such as "space-y-4". */
  bodyClassName?: string;
}

const SIZE_CLASS: Record<DialogSize, string> = {
  sm: "ui-dialog--sm",
  md: "ui-dialog--md",
  lg: "ui-dialog--lg",
  xl: "ui-dialog--xl",
};

/**
 * The one modal dialog. It portals to the document body on the dialog layer
 * (--ui-z-dialog), dims the window with --ui-scrim, and draws the shared
 * .ui-overlay-frame (--ui-radius-md, --ui-shadow-3). The frame has a header
 * with the title and optional description, optional fixed toolbar, a body
 * that scrolls, and an optional footer of actions, primary on the right.
 * A dialog without a footer gets a close button at the top right instead.
 *
 * Keyboard and focus come from useModalDialog: focus moves to the control
 * marked data-autofocus, or else the first control (toolbar, body, then
 * footer); Tab stays inside; Escape closes; focus returns to the opener. In a
 * stack of dialogs only the top one answers Escape and Tab. The close button
 * comes last in focus order, though it is drawn at the top right, so opening
 * a form never lands on it.
 *
 * Not a native <dialog>: showModal puts the dialog in the top layer and makes
 * everything else inert, which would hide and disable the menus, selects and
 * tooltips that Popover and Tooltip portal to the body above this layer.
 */
export default function Dialog({
  open,
  onClose,
  title,
  description,
  footer,
  size = "md",
  toolbar,
  children,
  closeButton = footer === undefined,
  closeLabel = "Close",
  dismissible = true,
  closeOnBackdrop = false,
  inertBackground = false,
  onSubmit,
  bodyClassName = "",
}: DialogProps) {
  const id = useId();
  const titleId = `${id}-title`;
  const descriptionId = `${id}-description`;
  const close = () => {
    if (dismissible) onClose();
  };
  const frameRef = useModalDialog<HTMLElement>(close, open, inertBackground);
  if (!open) return null;

  const content = (
    <>
      <header
        className={`ui-dialog-header ${closeButton ? "ui-dialog-header--closable" : ""} ${toolbar ? "ui-dialog-header--joined" : ""}`}
      >
        <h2 id={titleId} className="ui-dialog-title">
          {title}
        </h2>
        {description && (
          <div id={descriptionId} className="ui-dialog-description">
            {description}
          </div>
        )}
      </header>
      {toolbar && <div className="ui-dialog-toolbar">{toolbar}</div>}
      <div className={`ui-dialog-body ${bodyClassName}`}>{children}</div>
      {footer && <footer className="ui-dialog-footer">{footer}</footer>}
      {closeButton && (
        <IconButton
          label={closeLabel}
          tooltip={null}
          disabled={!dismissible}
          onClick={close}
          className="ui-dialog-close"
        >
          <Icon name="close" className="h-4 w-4" />
        </IconButton>
      )}
    </>
  );
  const frame = {
    role: "dialog",
    "aria-modal": true,
    "aria-labelledby": titleId,
    "aria-describedby": description ? descriptionId : undefined,
    tabIndex: -1,
    className: `ui-overlay-frame ui-dialog ${SIZE_CLASS[size]} animate-ui-pop`,
  } as const;

  return createPortal(
    <div
      className="ui-dialog-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        // Only a press that starts on the backdrop itself: a text selection
        // dragged out of a field and released here must keep the draft.
        if (closeOnBackdrop && event.target === event.currentTarget) close();
      }}
    >
      {onSubmit ? (
        <form
          ref={frameRef as RefObject<HTMLFormElement>}
          {...frame}
          onSubmit={onSubmit}
        >
          {content}
        </form>
      ) : (
        <div ref={frameRef as RefObject<HTMLDivElement>} {...frame}>
          {content}
        </div>
      )}
    </div>,
    document.body,
  );
}
