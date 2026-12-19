import type { HTMLAttributes, ReactNode } from "react";
import IconButton from "./IconButton";
import { Icon } from "./icons";

export type BannerTone = "neutral" | "warning" | "danger";
// Whole class names, so Tailwind keeps these component-layer rules.
const TONE_CLASS: Record<BannerTone, string> = {
  neutral: "",
  warning: "ui-banner--warning",
  danger: "ui-banner--danger",
};

/**
 * The one full-width bar above page content, for app-wide news such as an
 * available update, a model usage limit, or protection against closing the
 * window. It spans the window at the page gutter, uses label-size text, and
 * never draws a card. A problem inside one view is a Notice instead.
 *
 * Actions are small buttons (<Button size="sm">, so ui-button ui-button--sm),
 * at most two plus the icon-only dismiss. The shell shows at most one banner
 * at a time and lists the rest in Activity, so a banner never stacks with
 * another. It is a role="status" region unless `role` says otherwise.
 */
export default function Banner({
  tone = "neutral",
  title,
  children,
  icon,
  actions,
  onDismiss,
  dismissLabel = "Dismiss",
  role = "status",
  className = "",
  ...rest
}: Omit<HTMLAttributes<HTMLDivElement>, "title" | "role"> & {
  tone?: BannerTone;
  /** A short bold lead before the message. */
  title?: ReactNode;
  children?: ReactNode;
  /** Replaces the tone's icon; pass null for none. */
  icon?: ReactNode;
  actions?: ReactNode;
  /** Shows an icon-only close button with dismissLabel as its name. */
  onDismiss?: () => void;
  dismissLabel?: string;
  role?: "status" | "alert";
}) {
  const shown =
    icon === undefined ? (
      <Icon
        name={tone === "neutral" ? "info" : "warning"}
        className="ui-banner-icon"
      />
    ) : (
      icon
    );
  return (
    <div
      role={role}
      className={`ui-banner ${TONE_CLASS[tone]} ${className}`}
      {...rest}
    >
      {shown}
      <div className="ui-banner-message">
        {title && <span className="ui-banner-title">{title}</span>}
        {title && children ? " " : null}
        {children}
      </div>
      {actions && <div className="ui-banner-actions">{actions}</div>}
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
