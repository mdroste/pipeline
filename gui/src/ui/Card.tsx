import { useId, type HTMLAttributes, type ReactNode, type Ref } from "react";
import SectionHeading from "./SectionHeading";

/**
 * The one bordered group on a page: a hairline, a 10px radius and one padding.
 * With a `title` it is a section named by its heading. Never put a card, or
 * another border, inside a card; use Well, a hairline or an inline Notice.
 */
export default function Card({
  title,
  level = 2,
  action,
  className = "",
  children,
  ref,
  ...rest
}: {
  title?: ReactNode;
  /** The heading level of `title`. */
  level?: 2 | 3 | 4;
  /** A small button or two beside the title. */
  action?: ReactNode;
  children: ReactNode;
  ref?: Ref<HTMLElement>;
} & Omit<HTMLAttributes<HTMLElement>, "title">) {
  const titleId = useId();
  return (
    <section
      aria-labelledby={title && !rest["aria-label"] ? titleId : undefined}
      {...rest}
      ref={ref}
      className={`ui-page-card ${className}`}
    >
      {title && (
        <SectionHeading level={level} id={titleId} action={action}>
          {title}
        </SectionHeading>
      )}
      {children}
    </section>
  );
}
