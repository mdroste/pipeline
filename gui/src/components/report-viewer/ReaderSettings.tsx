import { createContext, useMemo, useRef, useState } from "react";
import Popover from "../../ui/Popover";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { useAppPreferences } from "../../lib/appPreferences";

/** How one report reads: its text size, line length and line spacing. */
export interface ReaderSettings {
  /** The text size in percent: the override, else the app's report size. */
  fontScale: number;
  setFontScale: (next: number | null) => void;
  serifReading?: boolean;
  setSerifReading: (next: boolean) => void;
  wideReading: boolean;
  setWideReading: (next: boolean) => void;
  relaxedLeading: boolean;
  setRelaxedLeading: (next: boolean) => void;
  /** Rises each time a host asks the reader to open its find bar. */
  findRequest: number;
  requestFind: () => void;
}

/**
 * Set by a host that draws the reading controls itself, as the report page
 * does in its tab row. A reader inside it hides its own toolbar and follows
 * these settings; any other reader keeps its own.
 */
export const ReaderSettingsContext = createContext<ReaderSettings | null>(null);

export function useReaderSettingsState(review = false): ReaderSettings {
  const { reportScale, typeface } = useAppPreferences();
  const [serifOverride, setSerifReading] = useState<boolean>();
  const serifReading = review
    ? (serifOverride ?? (typeface === "inter" || typeface === "source"))
    : undefined;
  const [fontOverride, setFontScale] = useState<number | null>(null);
  const [wideReading, setWideReading] = useState(false);
  const [relaxedLeading, setRelaxedLeading] = useState(true);
  const [findRequest, setFindRequest] = useState(0);
  const fontScale = fontOverride ?? reportScale;
  return useMemo(
    () => ({
      fontScale,
      setFontScale,
      serifReading,
      setSerifReading,
      wideReading,
      setWideReading,
      relaxedLeading,
      setRelaxedLeading,
      findRequest,
      requestFind: () => setFindRequest((count) => count + 1),
    }),
    [fontScale, serifReading, wideReading, relaxedLeading, findRequest],
  );
}

/** Text size, width and spacing. The labels are the reader's toolbar's. */
export function ReaderSettingsControls({
  settings,
  className = "",
}: {
  settings: ReaderSettings;
  className?: string;
}) {
  const { fontScale, setFontScale, wideReading, relaxedLeading } = settings;
  return (
    <div
      className={`flex max-w-full flex-wrap items-center gap-1 text-xs ${className}`}
    >
      <button
        aria-label="Decrease report text size"
        onClick={() => setFontScale(Math.max(85, fontScale - 5))}
        className="rounded px-2 py-1 hover:bg-gray-100 dark:hover:bg-gray-800"
      >
        A−
      </button>
      <button
        aria-label="Reset report text size"
        onClick={() => setFontScale(null)}
        className="rounded px-2 py-1 text-gray-500 hover:bg-gray-100 dark:hover:bg-gray-800"
      >
        {fontScale}%
      </button>
      <button
        aria-label="Increase report text size"
        onClick={() => setFontScale(Math.min(150, fontScale + 5))}
        className="rounded px-2 py-1 hover:bg-gray-100 dark:hover:bg-gray-800"
      >
        A+
      </button>
      {settings.serifReading !== undefined && (
        <button
          aria-pressed={settings.serifReading}
          onClick={() => settings.setSerifReading(!settings.serifReading)}
          className="rounded px-2 py-1 text-ink-muted hover:bg-sunken aria-pressed:bg-sunken"
        >
          Serif text
        </button>
      )}
      <button
        aria-pressed={wideReading}
        onClick={() => settings.setWideReading(!wideReading)}
        className="rounded border-l border-gray-200 px-2 py-1 text-gray-500 hover:bg-gray-100 dark:border-gray-700 dark:hover:bg-gray-800"
      >
        {wideReading ? "Comfort width" : "Wide text"}
      </button>
      <button
        aria-pressed={relaxedLeading}
        onClick={() => settings.setRelaxedLeading(!relaxedLeading)}
        className="rounded px-2 py-1 text-gray-500 hover:bg-gray-100 dark:hover:bg-gray-800"
      >
        {relaxedLeading ? "Compact lines" : "Relaxed lines"}
      </button>
    </div>
  );
}

/** Find and the reading settings, for a host's toolbar. */
export function ReaderSettingsButtons({
  settings,
}: {
  settings: ReaderSettings;
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      <IconButton
        label="Find in report"
        tooltip="Find in report (Ctrl+F)"
        size="sm"
        onClick={settings.requestFind}
      >
        <Icon name="search" />
      </IconButton>
      <IconButton
        ref={anchor}
        label="Reading settings"
        tooltip="Text size, width and line spacing"
        size="sm"
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
        className="font-semibold"
      >
        <span aria-hidden="true" className="text-[13px]">
          Aa
        </span>
      </IconButton>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label="Reading settings"
        align="end"
        className="p-1.5"
      >
        <ReaderSettingsControls settings={settings} />
      </Popover>
    </>
  );
}
