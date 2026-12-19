// Message actions the shared icon set has no mark for, drawn on its grid and
// stroke (ui/icons.tsx) so they sit beside Copy unchanged. Move them into the
// shared set if another surface needs them.
const common = {
  fill: "none",
  viewBox: "0 0 24 24",
  stroke: "currentColor",
  strokeWidth: 1.65,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
  "aria-hidden": true as const,
};

export type MessageIconName = "quote" | "edit" | "reply";

export function MessageIcon({
  name,
  className = "h-4 w-4",
}: {
  name: MessageIconName;
  className?: string;
}) {
  switch (name) {
    case "quote":
      return (
        <svg {...common} className={className}>
          <path d="M9 7H6a1 1 0 0 0-1 1v3a1 1 0 0 0 1 1h3v1a4 4 0 0 1-4 4" />
          <path d="M19 7h-3a1 1 0 0 0-1 1v3a1 1 0 0 0 1 1h3v1a4 4 0 0 1-4 4" />
        </svg>
      );
    case "edit":
      return (
        <svg {...common} className={className}>
          <path d="M4 20h4L19 9l-4-4L4 16v4Z" />
          <path d="m13.5 6.5 4 4" />
        </svg>
      );
    case "reply":
      return (
        <svg {...common} className={className}>
          <path d="M10 8 5 12l5 4" />
          <path d="M5 12h9a5 5 0 0 1 5 5v1" />
        </svg>
      );
  }
}
