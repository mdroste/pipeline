import type { HTMLAttributes, ReactNode } from "react";

// Whole class names, so Tailwind keeps their rules.
const layouts = {
  rows: "ui-facts ui-facts--rows",
  inline: "ui-facts ui-facts--inline",
};

/**
 * Labels and their values: a run's details, a file's size and date. "rows" (the
 * default) gives each fact a line with one label column; "inline" runs them
 * along one wrapping line, for a header. Its children are `Fact`s.
 */
export function Facts({
  layout = "rows",
  className = "",
  ...rest
}: { layout?: keyof typeof layouts } & HTMLAttributes<HTMLDListElement>) {
  return <dl {...rest} className={`${layouts[layout]} ${className}`} />;
}

/** One label and its value, inside `Facts`. */
export function Fact({
  label,
  children,
}: {
  label: ReactNode;
  children: ReactNode;
}) {
  return (
    <div className="ui-fact">
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}
