// The app's one icon set (stroke icons drawn for 18px; see ICON_SIZE for
// the three sizes). NavRail, Home, and new surfaces draw from here; do not
// redraw these paths locally.
import type { CSSProperties } from "react";
export type IconName =
  | "home"
  | "new"
  | "assistant"
  | "review"
  | "tasks"
  | "activity"
  | "history"
  | "project"
  | "designer"
  | "help"
  | "settings"
  | "arrow"
  | "plus"
  | "chevron-down"
  | "check"
  | "close"
  | "more"
  | "attach"
  | "file"
  | "book"
  | "notes"
  | "manuscript"
  | "grid"
  | "folder"
  | "folder-open"
  | "data"
  | "result"
  | "import"
  | "stop"
  | "play"
  | "pause"
  | "arrow-up"
  | "warning"
  | "sidebar"
  | "search"
  | "chevron-right"
  | "arrow-left"
  | "columns"
  | "code"
  | "image"
  | "table"
  | "media"
  | "microphone"
  | "link"
  | "copy"
  | "export"
  | "archive"
  | "arrow-down"
  | "chevron-left"
  | "info"
  | "minus"
  | "clock"
  | "grip"
  | "lock"
  | "eye"
  | "pin"
  | "external"
  | "branch";

/** The icon sizes: 14px for dense metadata, 16px in rows, 18px (the default
 * without a className) for navigation. Nothing smaller: the strokes are drawn
 * for 18px and blur below 14px. An icon directly inside a Button, IconButton
 * or .ui-button needs no size: the control gives it 14px or 16px. */
const ICON_SIZE = {
  sm: "h-3.5 w-3.5",
  md: "h-4 w-4",
  lg: "h-[18px] w-[18px]",
} as const;

export function Icon({
  name,
  size,
  keepSize = false,
  className,
  style,
}: {
  name: IconName;
  /** One of ICON_SIZE; combines with className (layout, color). */
  size?: keyof typeof ICON_SIZE;
  /** Keep this size inside a button too. Only for a button drawn as a card or
   * a row, whose icon belongs to its text and not to the control. */
  keepSize?: boolean;
  /** Without size, this sets the size too (h-4 w-4). */
  className?: string;
  style?: CSSProperties;
}) {
  const common = {
    className: size
      ? `${ICON_SIZE[size]}${className ? ` ${className}` : ""}`
      : (className ?? ICON_SIZE.lg),
    style,
    fill: "none",
    viewBox: "0 0 24 24",
    stroke: "currentColor",
    strokeWidth: 1.65,
    "aria-hidden": true as const,
    "data-keep-size": keepSize ? "" : undefined,
  };

  switch (name) {
    case "microphone":
      return (
        <svg {...common} strokeLinecap="round">
          <rect x="9" y="2" width="6" height="13" rx="3" />
          <path d="M5 11a7 7 0 0 0 14 0M12 18v4m-3 0h6" />
        </svg>
      );
    case "info":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="9" />
          <path strokeLinecap="round" d="M12 11v6m0-10h.01" />
        </svg>
      );
    case "branch":
      return (
        <svg {...common}>
          <circle cx="7" cy="6" r="2.25" />
          <circle cx="7" cy="18" r="2.25" />
          <circle cx="17" cy="8" r="2.25" />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M7 8.25v7.5m10-5.5V11a3.5 3.5 0 0 1-3.5 3.5H7"
          />
        </svg>
      );
    case "external":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M14 4.5h5.5V10m0-5.5-8.5 8.5m7.5 1v4a1.5 1.5 0 0 1-1.5 1.5H6A1.5 1.5 0 0 1 4.5 18V7A1.5 1.5 0 0 1 6 5.5h4"
          />
        </svg>
      );
    case "minus":
      return (
        <svg {...common}>
          <path strokeLinecap="round" d="M5 12h14" />
        </svg>
      );
    case "chevron-left":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="m15 6-6 6 6 6"
          />
        </svg>
      );
    case "lock":
      return (
        <svg {...common}>
          <rect x="5" y="10.5" width="14" height="10" rx="2" />
          <path strokeLinecap="round" d="M8.5 10.5V7.5a3.5 3.5 0 0 1 7 0v3" />
        </svg>
      );
    case "eye":
      return (
        <svg {...common}>
          <path
            strokeLinejoin="round"
            d="M2.75 12S6 5.75 12 5.75 21.25 12 21.25 12 18 18.25 12 18.25 2.75 12 2.75 12Z"
          />
          <circle cx="12" cy="12" r="2.75" />
        </svg>
      );
    case "copy":
      return (
        <svg {...common}>
          <rect x="8" y="8" width="12" height="12" rx="2" />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M16 8V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v9a2 2 0 0 0 2 2h3"
          />
        </svg>
      );
    case "export":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M12 15V3m-4 4 4-4 4 4M5 13v6a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-6"
          />
        </svg>
      );
    case "archive":
      return (
        <svg {...common}>
          <rect x="3" y="3" width="18" height="4" rx="1" />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M5 7v13h14V7M10 11h4"
          />
        </svg>
      );
    case "arrow-down":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M12 5v14m-6-6 6 6 6-6"
          />
        </svg>
      );
    case "book":
      return (
        <svg {...common}>
          <path
            strokeLinejoin="round"
            d="M12 6c-3-2-6-2-9-1v14c3-1 6-1 9 1 3-2 6-2 9-1V5c-3-1-6-1-9 1Zm0 0v14"
          />
        </svg>
      );
    case "notes":
      return (
        <svg {...common}>
          <rect x="5" y="3" width="15" height="18" rx="2" />
          <path strokeLinecap="round" d="M3 7h4m-4 5h4m-4 5h4m4-10h5m-5 4h4" />
        </svg>
      );
    case "manuscript":
      return (
        <svg {...common}>
          <path
            strokeLinejoin="round"
            strokeLinecap="round"
            d="M19 7V5a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v15a1 1 0 0 0 1 1h11M8 8h6m-6 4h3m9-3 2 2-8 8-3 1 1-3Z"
          />
        </svg>
      );
    case "grid":
      return (
        <svg {...common}>
          <rect x="3" y="3" width="7" height="7" rx="1.5" />
          <rect x="14" y="3" width="7" height="7" rx="1.5" />
          <rect x="3" y="14" width="7" height="7" rx="1.5" />
          <rect x="14" y="14" width="7" height="7" rx="1.5" />
        </svg>
      );
    case "home":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="m4 10 8-6.5 8 6.5v8.25A1.75 1.75 0 0 1 18.25 20H5.75A1.75 1.75 0 0 1 4 18.25V10Z"
          />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M9.25 20v-6.25h5.5V20"
          />
        </svg>
      );
    case "new":
    case "plus":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M12 5v14M5 12h14"
          />
        </svg>
      );
    case "assistant":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M5 18.5 3.5 21V5A2 2 0 0 1 5.5 3h13a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H7l-2 1.5Z"
          />
          <path strokeLinecap="round" d="M7.5 8h9M7.5 12h6" />
        </svg>
      );
    case "review":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M14 3.5H6A1.5 1.5 0 0 0 4.5 5v14A1.5 1.5 0 0 0 6 20.5h12a1.5 1.5 0 0 0 1.5-1.5V9L14 3.5ZM14 3.5V9h5.5M8 14l2.5 2.5L16 11"
          />
        </svg>
      );
    case "tasks":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M16.5 3 20 6.5 16.5 10M4 11.5v-2a3 3 0 0 1 3-3h13M7.5 21 4 17.5 7.5 14M20 12.5v2a3 3 0 0 1-3 3H4"
          />
        </svg>
      );
    case "activity":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M3 12h4l3-7 4 14 3-7h4"
          />
        </svg>
      );
    case "history":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M3.5 4.5v5h5M3.8 9a8.25 8.25 0 1 1 .3 6M12 7.5V12l3 2"
          />
        </svg>
      );
    case "project":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M3.75 7.25h6l1.5 2h9v8.5a2 2 0 0 1-2 2H5.75a2 2 0 0 1-2-2V7.25Z"
          />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M5.75 7.25V5.5a1.5 1.5 0 0 1 1.5-1.5h4.25l1.5 2h4.75a1.5 1.5 0 0 1 1.5 1.5v1.75"
          />
        </svg>
      );
    case "designer":
      return (
        <svg {...common}>
          <circle cx="6" cy="6" r="2.25" />
          <circle cx="18" cy="12" r="2.25" />
          <circle cx="6" cy="18" r="2.25" />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M8.25 6h2.25A3.5 3.5 0 0 1 14 9.5v0A2.5 2.5 0 0 0 16.5 12M8.25 18h2.25A3.5 3.5 0 0 0 14 14.5v0A2.5 2.5 0 0 1 16.5 12"
          />
        </svg>
      );
    case "help":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="8.25" />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M9.85 9.35a2.3 2.3 0 1 1 3.32 2.07c-.72.4-1.17.83-1.17 1.58v.25M12 16.75h.01"
          />
        </svg>
      );
    case "settings":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="2.75" />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M19 13.25v-2.5l-2.05-.52a5.7 5.7 0 0 0-.55-1.32l1.08-1.82-1.77-1.77-1.82 1.08a5.7 5.7 0 0 0-1.32-.55L12.05 3h-2.5l-.52 2.05a5.7 5.7 0 0 0-1.32.55L5.9 4.52 4.12 6.29 5.2 8.11a5.7 5.7 0 0 0-.55 1.32L2.6 9.95v2.5l2.05.52c.13.46.31.9.55 1.32l-1.08 1.82 1.77 1.77 1.82-1.08c.42.24.86.42 1.32.55l.52 2.05h2.5l.52-2.05c.46-.13.9-.31 1.32-.55l1.82 1.08 1.77-1.77-1.08-1.82c.24-.42.42-.86.55-1.32L19 13.25Z"
          />
        </svg>
      );
    case "search":
      return (
        <svg {...common}>
          <circle cx="11" cy="11" r="6.5" />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="m20 20-4.3-4.3"
          />
        </svg>
      );
    case "chevron-down":
      return (
        <svg {...common}>
          <path strokeLinecap="round" strokeLinejoin="round" d="m6 9 6 6 6-6" />
        </svg>
      );
    case "check":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="m5 12 4 4L19 6"
          />
        </svg>
      );
    case "close":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="m6 6 12 12M6 18 18 6"
          />
        </svg>
      );
    case "more":
      return (
        <svg {...common}>
          <g fill="currentColor" stroke="none">
            <circle cx="5.5" cy="12" r="1.5" />
            <circle cx="12" cy="12" r="1.5" />
            <circle cx="18.5" cy="12" r="1.5" />
          </g>
        </svg>
      );
    case "attach":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M20 11.5 12.4 19a4.6 4.6 0 0 1-6.5-6.5l7.8-7.8a3.1 3.1 0 0 1 4.4 4.4l-7.7 7.7a1.6 1.6 0 0 1-2.3-2.3l7-7"
          />
        </svg>
      );
    case "file":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M14 3.5H7A1.5 1.5 0 0 0 5.5 5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V8L14 3.5ZM14 3.5V8h4.5M8.5 12.5h7M8.5 16h5"
          />
        </svg>
      );
    case "folder":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M3.75 7.25h6l1.5 2h9v8.5a2 2 0 0 1-2 2H5.75a2 2 0 0 1-2-2V7.25Z"
          />
        </svg>
      );
    case "folder-open":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M3 18V6a1.5 1.5 0 0 1 1.5-1.5H9l2.25 2.75h6.25A1.5 1.5 0 0 1 19 8.75V10M3 18l3.5-8h15l-3.5 8a2.5 2.5 0 0 1-2.25 1.5H5A2 2 0 0 1 3 18Z"
          />
        </svg>
      );
    case "data":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M5 6.5C5 5.1 8.1 4 12 4s7 1.1 7 2.5S15.9 9 12 9 5 7.9 5 6.5ZM5 6.5V12c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5V6.5M5 12v5.5c0 1.4 3.1 2.5 7 2.5s7-1.1 7-2.5V12"
          />
        </svg>
      );
    case "result":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M5 19V5M5 19h14M9 15v-4M13 15V8M17 15v-6"
          />
        </svg>
      );
    case "import":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M12 15V4m-4 4 4-4 4 4M5 14v4.5A1.5 1.5 0 0 0 6.5 20h11a1.5 1.5 0 0 0 1.5-1.5V14"
          />
        </svg>
      );
    case "play":
      return (
        <svg {...common}>
          <path
            d="M8 5.6v12.8a1 1 0 0 0 1.52.85l10.24-6.4a1 1 0 0 0 0-1.7L9.52 4.75A1 1 0 0 0 8 5.6Z"
            fill="currentColor"
            stroke="none"
          />
        </svg>
      );
    case "pause":
      return (
        <svg {...common}>
          <rect
            x="7"
            y="6"
            width="3.5"
            height="12"
            rx="1"
            fill="currentColor"
            stroke="none"
          />
          <rect
            x="13.5"
            y="6"
            width="3.5"
            height="12"
            rx="1"
            fill="currentColor"
            stroke="none"
          />
        </svg>
      );
    case "stop":
      return (
        <svg {...common}>
          <rect
            x="7"
            y="7"
            width="10"
            height="10"
            rx="2"
            fill="currentColor"
            stroke="none"
          />
        </svg>
      );
    case "arrow-up":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M12 19V5m-6 6 6-6 6 6"
          />
        </svg>
      );
    case "warning":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M12 4.5 3.5 19h17L12 4.5ZM12 10v4.5M12 17h.01"
          />
        </svg>
      );
    case "sidebar":
      return (
        <svg {...common}>
          <rect x="3.5" y="5" width="17" height="14" rx="2.5" />
          <path strokeLinecap="round" d="M9.5 5v14" />
        </svg>
      );
    case "arrow":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M5 12h14m-5-5 5 5-5 5"
          />
        </svg>
      );
    case "arrow-left":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M19 12H5m5-5-5 5 5 5"
          />
        </svg>
      );
    case "chevron-right":
      return (
        <svg {...common}>
          <path strokeLinecap="round" strokeLinejoin="round" d="m9 6 6 6-6 6" />
        </svg>
      );
    case "columns":
      return (
        <svg {...common}>
          <rect x="3.5" y="5" width="17" height="14" rx="2.5" />
          <path strokeLinecap="round" d="M12 5v14" />
        </svg>
      );
    case "code":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M14 3.5H7A1.5 1.5 0 0 0 5.5 5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V8L14 3.5ZM14 3.5V8h4.5M10.5 12l-2 2.25 2 2.25M13.5 12l2 2.25-2 2.25"
          />
        </svg>
      );
    case "image":
      return (
        <svg {...common}>
          <rect x="3.5" y="5" width="17" height="14" rx="2" />
          <circle cx="8.75" cy="10" r="1.5" />
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="m4 17 4.75-4 3.25 2.75L15.5 12l5 4.5"
          />
        </svg>
      );
    case "table":
      return (
        <svg {...common}>
          <rect x="3.5" y="5" width="17" height="14" rx="2" />
          <path strokeLinecap="round" d="M3.5 10h17M3.5 14.5h17M10 10v9" />
        </svg>
      );
    case "media":
      return (
        <svg {...common}>
          <rect x="3.5" y="5" width="17" height="14" rx="2" />
          <path strokeLinejoin="round" d="M10 9.25v5.5l4.5-2.75-4.5-2.75Z" />
        </svg>
      );
    case "clock":
      return (
        <svg {...common}>
          <circle cx="12" cy="12" r="8.5" />
          <path strokeLinecap="round" d="M12 7v5l3 2" />
        </svg>
      );
    case "grip":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            d="M9 5h.01M15 5h.01M9 12h.01M15 12h.01M9 19h.01M15 19h.01"
            strokeWidth="3"
          />
        </svg>
      );
    case "link":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M7 17 17 7m-8 0h8v8"
          />
        </svg>
      );
    case "pin":
      return (
        <svg {...common}>
          <path
            strokeLinecap="round"
            strokeLinejoin="round"
            d="M8.5 4.5h7M9.5 4.5v5.25L6.5 13v1.5h11V13l-3-3.25V4.5M12 14.5V20"
          />
        </svg>
      );
  }
}
