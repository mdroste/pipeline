import type { HTMLAttributes, ReactNode, Ref } from "react";

/**
 * A heading below the page title. "title" (14px) names a section or a card;
 * "label" (12px, muted) is the caption of a group of rows or fields. Pane and
 * dialog titles are the only 16px headings and come with PaneHeader and Dialog.
 * It renders the heading level it is given, so the page's outline stays right
 * whatever the look. `action` sits at the end of the line.
 */
export default function SectionHeading({
  level,
  look = "title",
  action,
  className = "",
  children,
  ...rest
}: {
  level: 2 | 3 | 4;
  look?: "title" | "label";
  /** A small button or two at the end of the line. */
  action?: ReactNode;
  children: ReactNode;
  /** The heading itself, for script that moves focus to it. */
  ref?: Ref<HTMLHeadingElement>;
} & HTMLAttributes<HTMLHeadingElement>) {
  const Heading = `h${level}` as const;
  const style = look === "title" ? "ui-section-title" : "ui-section-label";
  if (!action)
    return (
      <Heading {...rest} className={`${style} ${className}`}>
        {children}
      </Heading>
    );
  return (
    <div className={`ui-section-heading ${className}`}>
      <Heading {...rest} className={style}>
        {children}
      </Heading>
      {action}
    </div>
  );
}
