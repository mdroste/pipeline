// Find and the reading settings of a Markdown source. They sit in the toolbar
// of the pane that shows it, so the reader draws no controls over the text.
// A pane is wrapped in SourceReading, its reader in SourceReader, and its
// toolbar holds SourceReadingButtons, which show only beside a reader.
import {
  createContext,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import {
  ReaderSettingsButtons,
  ReaderSettingsContext,
  useReaderSettingsState,
  type ReaderSettings,
} from "../report-viewer/ReaderSettings";

interface ReadingPane {
  settings: ReaderSettings;
  /** How many readers are on screen. */
  readers: number;
  /** Counts a reader while it is mounted. */
  add: () => () => void;
}

const ReadingPaneContext = createContext<ReadingPane | null>(null);

/** One pane of Sources. Inside another, it leaves the toolbar to that one. */
export function SourceReading({ children }: { children: ReactNode }) {
  const outer = useContext(ReadingPaneContext);
  const settings = useReaderSettingsState();
  const [readers, setReaders] = useState(0);
  const add = useCallback(() => {
    setReaders((count) => count + 1);
    return () => setReaders((count) => count - 1);
  }, []);
  const own = useMemo(
    () => ({ settings, readers, add }),
    [settings, readers, add],
  );
  return (
    <ReadingPaneContext.Provider value={outer ?? own}>
      {children}
    </ReadingPaneContext.Provider>
  );
}

/** Around a reader: it follows the pane's settings and answers its Find. */
export function SourceReader({ children }: { children: ReactNode }) {
  const pane = useContext(ReadingPaneContext);
  const add = pane?.add;
  useLayoutEffect(() => add?.(), [add]);
  return (
    <ReaderSettingsContext.Provider value={pane?.settings ?? null}>
      {children}
    </ReaderSettingsContext.Provider>
  );
}

export function SourceReadingButtons() {
  const pane = useContext(ReadingPaneContext);
  return pane && pane.readers > 0 ? (
    <ReaderSettingsButtons settings={pane.settings} />
  ) : null;
}
