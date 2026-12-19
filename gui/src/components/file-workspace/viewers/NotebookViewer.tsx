// A read-only view of a saved Jupyter notebook. Saved outputs can hold anything,
// so HTML and JavaScript outputs are never run: their plain text is shown instead.
import { memo, useEffect, useMemo, useRef, useState } from "react";
import { ReportMarkdownBlock } from "../../ReportViewer";
import HighlightedCode from "../HighlightedCode";
import ReportIssueLink from "../../ReportIssueLink";
import { useFindBar } from "../../../hooks/useFindBar";
import IconButton from "../../../ui/IconButton";
import Button from "../../../ui/Button";
import Notice from "../../../ui/Notice";
import Spinner from "../../../ui/Spinner";
import { Icon } from "../../../ui/icons";
import { workbenchErrorMessage } from "../../../lib/workbenchError";

type Multiline = string | string[];
interface NotebookOutput {
  output_type?: string;
  text?: Multiline;
  name?: string;
  ename?: string;
  evalue?: string;
  traceback?: string[];
  data?: Record<string, Multiline>;
}
interface NotebookCell {
  cell_type?: string;
  source?: Multiline;
  outputs?: NotebookOutput[];
  execution_count?: number | null;
}
interface Notebook {
  cells?: NotebookCell[];
  metadata?: {
    kernelspec?: { language?: string };
    language_info?: { name?: string };
  };
}
const PAGE = 100;
const joined = (value: Multiline | undefined) =>
  Array.isArray(value) ? value.join("") : (value ?? "");
// eslint-disable-next-line no-control-regex
const stripAnsi = (text: string) =>
  text.replace(/\u001b\[[0-9;]*[A-Za-z]/g, "");

export function parseNotebook(text: string): Notebook | null {
  try {
    const value = JSON.parse(text) as Notebook;
    return Array.isArray(value?.cells) ? value : null;
  } catch {
    return null;
  }
}
function Output({ output }: { output: NotebookOutput }) {
  const data = output.data;
  const image = (mime: string) => joined(data?.[mime]).replace(/\s/g, "");
  if (data?.["image/png"] || data?.["image/jpeg"]) {
    const mime = data["image/png"] ? "image/png" : "image/jpeg";
    return (
      <img
        alt="Notebook output"
        className="file-notebook-image"
        src={`data:${mime};base64,${image(mime)}`}
      />
    );
  }
  if (data?.["image/svg+xml"])
    return (
      <img
        alt="Notebook output"
        className="file-notebook-image"
        src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(joined(data["image/svg+xml"]))}`}
      />
    );
  if (output.output_type === "error")
    return (
      <pre className="file-notebook-error">
        {stripAnsi(
          output.traceback?.join("\n") ??
            `${output.ename ?? "Error"}: ${output.evalue ?? ""}`,
        )}
      </pre>
    );
  const text = data ? joined(data["text/plain"]) : joined(output.text);
  if (!text) return null;
  return <pre>{stripAnsi(text)}</pre>;
}
/** Memoized, so typing in the find bar never renders the cells again. */
const Cell = memo(function Cell({
  cell,
  language,
}: {
  cell: NotebookCell;
  language: string;
}) {
  if (cell.cell_type === "markdown")
    return (
      <div className="file-notebook-cell report-content">
        <ReportMarkdownBlock markdown={joined(cell.source)} />
      </div>
    );
  if (cell.cell_type === "code")
    return (
      <div className="file-notebook-cell">
        <span className="file-notebook-count">
          [{cell.execution_count ?? " "}]
        </span>
        <HighlightedCode text={joined(cell.source)} language={language} />
        {cell.outputs?.map((output, outputIndex) => (
          <div key={outputIndex} className="file-notebook-output">
            <Output output={output} />
          </div>
        ))}
      </div>
    );
  return <pre className="file-notebook-cell">{joined(cell.source)}</pre>;
});
export default function NotebookViewer({
  text,
  load,
  path,
}: {
  /** The whole file when it fits in the editor. */
  text: string | null;
  /** Reads the whole file when `text` is only its beginning. */
  load?: () => Promise<string>;
  path: string;
}) {
  const [loaded, setLoaded] = useState<string | null>(null);
  const [error, setError] = useState("");
  const [shown, setShown] = useState(PAGE);
  useEffect(() => {
    if (text !== null || !load) return;
    let live = true;
    load().then(
      (value) => live && setLoaded(value),
      (e) =>
        live &&
        setError(`Couldn't read this notebook. ${workbenchErrorMessage(e)}`),
    );
    return () => {
      live = false;
    };
  }, [text, load]);
  const notebookText = text ?? loaded ?? "";
  const notebook = useMemo(() => parseNotebook(notebookText), [notebookText]);
  // One find bar searches every cell shown, code and outputs included.
  const cellsRef = useRef<HTMLDivElement>(null);
  const find = useFindBar(cellsRef, `${notebookText.length}:${shown}`);
  // The find bar wraps matches in <mark>, and React must never diff against
  // that DOM. New notebook text remounts the cells if the find bar has changed
  // them since they mounted, as in ReportViewer.
  const [mount, setMount] = useState({
    text: notebookText,
    key: 0,
    mutations: find.mutations,
  });
  let cellsKey = mount.key;
  if (mount.text !== notebookText) {
    cellsKey = find.mutations === mount.mutations ? mount.key : mount.key + 1;
    setMount({ text: notebookText, key: cellsKey, mutations: find.mutations });
  }
  if (error)
    return (
      <Notice tone="error" role="alert" className="file-pane-notice">
        {error}
        <ReportIssueLink />
      </Notice>
    );
  if (text === null && loaded === null)
    return <Spinner label="Reading notebook…" />;
  if (!notebook)
    return (
      <Notice tone="error" role="alert" className="file-pane-notice">
        Couldn't read this notebook. Use Source to inspect it.
        <ReportIssueLink />
      </Notice>
    );
  const language =
    notebook.metadata?.language_info?.name ??
    notebook.metadata?.kernelspec?.language ??
    "python";
  const cells = notebook.cells ?? [];
  return (
    <div
      className="file-notebook"
      aria-label={`Notebook: ${path}`}
      onClickCapture={(event) => {
        const link =
          event.target instanceof Element
            ? event.target.closest("a[href^='#']")
            : null;
        const href = link?.getAttribute("href");
        if (!href) return;
        // A link within the notebook must never navigate the app shell.
        event.preventDefault();
        let id: string;
        try {
          id = decodeURIComponent(href.slice(1));
        } catch {
          return;
        }
        const target = Array.from(
          cellsRef.current?.querySelectorAll<HTMLElement>("[id]") ?? [],
        ).find((node) => node.id === id);
        if (!target) return;
        target.scrollIntoView({ block: "start" });
        if (!target.hasAttribute("tabindex")) target.tabIndex = -1;
        target.focus({ preventScroll: true });
      }}
    >
      {find.open && (
        <div className="sticky top-0 z-ui-sticky h-0">
          <div className="ui-overlay-frame absolute right-0 top-0 flex max-w-full flex-wrap items-center gap-1 p-2">
            <input
              autoFocus
              aria-label="Find in notebook"
              value={find.query}
              onChange={(e) => find.setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") {
                  e.preventDefault();
                  if (e.shiftKey) find.prev();
                  else find.next();
                }
                if (e.key === "Escape") find.close();
              }}
              placeholder="Find in notebook…"
              className="w-44 bg-transparent px-1.5 py-0.5 text-sm text-ink"
            />
            <span className="min-w-[3rem] text-right text-xs tabular-nums text-ink-muted">
              {find.count > 0
                ? `${find.current + 1}/${find.count}${find.capped ? "+" : ""}`
                : "0/0"}
            </span>
            <IconButton
              size="sm"
              label="Previous match"
              tooltip="Previous match (Shift+Enter)"
              onClick={find.prev}
              disabled={find.count === 0}
            >
              <Icon name="arrow-up" className="h-4 w-4" />
            </IconButton>
            <IconButton
              size="sm"
              label="Next match"
              tooltip="Next match (Enter)"
              onClick={find.next}
              disabled={find.count === 0}
            >
              <Icon name="arrow-down" className="h-4 w-4" />
            </IconButton>
            <IconButton
              label="Close find"
              onClick={find.close}
              tooltip="Close (Esc)"
            >
              <Icon name="close" className="h-4 w-4" />
            </IconButton>
          </div>
        </div>
      )}
      <div key={cellsKey} ref={cellsRef} className="file-notebook-cells">
        {cells.slice(0, shown).map((cell, index) => (
          <Cell key={index} cell={cell} language={language} />
        ))}
      </div>
      {cells.length > shown && (
        <Button
          size="sm"
          className="mt-2"
          onClick={() => setShown((old) => old + PAGE)}
        >
          Show more cells ({cells.length - shown} remaining)
        </Button>
      )}
    </div>
  );
}
