import {
  createContext,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import Button from "../../ui/Button";
import Popover from "../../ui/Popover";
import IconButton from "../../ui/IconButton";
import SegmentedControl from "../../ui/SegmentedControl";
import { Icon } from "../../ui/icons";
import { useAppPreferences } from "../../lib/appPreferences";
import { comboLabel } from "../app/shortcuts";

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

/** The line height of the reading column, for every reader. */
export const lineHeight = ({ relaxedLeading }: ReaderSettings) =>
  relaxedLeading ? 1.75 : 1.5;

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

/** One labelled row of the reading settings. */
function SettingRow({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-4">
      <span className="text-ui-label text-ink-muted">{label}</span>
      {children}
    </div>
  );
}

/**
 * Text size, width, spacing and typeface. Each choice is a labelled row whose
 * options keep their names, so the selected one is both visible and announced.
 */
function ReaderSettingsControls({
  settings,
  className = "",
}: {
  settings: ReaderSettings;
  className?: string;
}) {
  const { fontScale, setFontScale, wideReading, relaxedLeading } = settings;
  return (
    <div className={`flex min-w-64 flex-col gap-2.5 p-1.5 ${className}`}>
      <SettingRow label="Text size">
        <div className="flex items-center gap-0.5">
          <Button
            variant="quiet"
            size="sm"
            aria-label="Decrease report text size"
            onClick={() => setFontScale(Math.max(85, fontScale - 5))}
            className="text-ink"
          >
            A−
          </Button>
          <Button
            variant="quiet"
            size="sm"
            aria-label="Reset report text size"
            onClick={() => setFontScale(null)}
            className="tabular-nums"
          >
            {fontScale}%
          </Button>
          <Button
            variant="quiet"
            size="sm"
            aria-label="Increase report text size"
            onClick={() => setFontScale(Math.min(150, fontScale + 5))}
            className="text-ink"
          >
            A+
          </Button>
        </div>
      </SettingRow>
      <SettingRow label="Width">
        <SegmentedControl
          label="Text width"
          value={wideReading ? "wide" : "comfortable"}
          options={[
            { value: "comfortable", label: "Comfortable" },
            { value: "wide", label: "Wide" },
          ]}
          onChange={(value) => settings.setWideReading(value === "wide")}
        />
      </SettingRow>
      <SettingRow label="Spacing">
        <SegmentedControl
          label="Line spacing"
          value={relaxedLeading ? "relaxed" : "compact"}
          options={[
            { value: "compact", label: "Compact" },
            { value: "relaxed", label: "Relaxed" },
          ]}
          onChange={(value) => settings.setRelaxedLeading(value === "relaxed")}
        />
      </SettingRow>
      {settings.serifReading !== undefined && (
        <SettingRow label="Typeface">
          <SegmentedControl
            label="Report typeface"
            value={settings.serifReading ? "serif" : "sans"}
            options={[
              { value: "sans", label: "Sans serif" },
              { value: "serif", label: "Serif" },
            ]}
            onChange={(value) => settings.setSerifReading(value === "serif")}
          />
        </SettingRow>
      )}
    </div>
  );
}

/** Find and the reading settings, for a host's toolbar. */
export function ReaderSettingsButtons({
  settings,
  hideFind = false,
  size = "sm",
}: {
  settings: ReaderSettings;
  hideFind?: boolean;
  /** "xs" in a pane's toolbar, to match the controls beside it. */
  size?: "xs" | "sm";
}) {
  const anchor = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  return (
    <>
      {!hideFind && (
        <IconButton
          label="Find"
          tooltip={`Find (${comboLabel(["mod", "F"])})`}
          size={size}
          onClick={settings.requestFind}
        >
          <Icon name="search" />
        </IconButton>
      )}
      <IconButton
        ref={anchor}
        label="Reading settings"
        tooltip="Text size, width, spacing and typeface"
        size={size}
        aria-haspopup="dialog"
        aria-expanded={open}
        onClick={() => setOpen((value) => !value)}
        className="font-semibold"
      >
        <span aria-hidden="true" className="text-ui-label">
          Aa
        </span>
      </IconButton>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        label="Reading settings"
        align="end"
        className="p-2"
      >
        <ReaderSettingsControls settings={settings} />
      </Popover>
    </>
  );
}
