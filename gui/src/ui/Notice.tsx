import type { HTMLAttributes, ReactNode, Ref } from "react";
import IconButton from "./IconButton";
import { Icon } from "./icons";

export type NoticeTone = "info" | "warning" | "error";
// Whole class names, so Tailwind keeps these component-layer rules.
const TONE_CLASS: Record<NoticeTone, string> = {
  info: "ui-notice--info",
  warning: "ui-notice--warning",
  error: "ui-notice--error",
};

/**
 * The one inline message inside a view or section, on .ui-notice. Use it for
 * a failed load or save ("Couldn't …" plus the reason and Retry as `action`),
 * a risk to read before acting, or neutral information. Text is a full
 * sentence ending in a period. A bar across the top of the page is a Banner;
 * a result of background work is a toast.
 *
 * variant="inline" is the same message as a line of colored text with no box,
 * for an error or warning that belongs to the field, row or list beside it.
 * Keep the box for a message that has a title or stands alone on a page.
 *
 * A notice is silent by default, so one already on the page never interrupts.
 * Pass role="status" when it appears while the researcher waits, and
 * role="alert" only for an error caused by what they just did.
 */
export default function Notice({
  tone = "info",
  variant = "boxed",
  title,
  children,
  action,
  onDismiss,
  dismissLabel = "Dismiss",
  role,
  className = "",
  ref,
  ...rest
}: Omit<HTMLAttributes<HTMLDivElement>, "title" | "role"> & {
  tone?: NoticeTone;
  variant?: "boxed" | "inline";
  /** A short bold lead, such as "Couldn't save the draft." */
  title?: ReactNode;
  children?: ReactNode;
  /** One or two small buttons, such as Retry, at the end of the message. */
  action?: ReactNode;
  /** Shows an icon-only close button. */
  onDismiss?: () => void;
  dismissLabel?: string;
  role?: "status" | "alert" | "note";
  ref?: Ref<HTMLDivElement>;
}) {
  return (
    <div
      ref={ref}
      role={role}
      className={`ui-notice ${TONE_CLASS[tone]} ui-notice-frame ${
        variant === "inline" ? "ui-notice--inline" : ""
      } ${className}`}
      {...rest}
    >
      <div className="ui-notice-body">
        {title && <p className="ui-notice-title">{title}</p>}
        {children}
      </div>
      {action && <div className="ui-notice-actions">{action}</div>}
      {onDismiss && (
        <IconButton
          size="sm"
          label={dismissLabel}
          tooltip={null}
          onClick={onDismiss}
          className="ui-dismiss"
        >
          <Icon name="close" className="h-4 w-4" />
        </IconButton>
      )}
    </div>
  );
}
