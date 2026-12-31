// A Stata or Parquet file: what it declares about its variables, and a Stata
// file's rows a page at a time. The backend reads the header and variable
// lists without the data, so a file of any size opens at once.
import { useEffect, useState, type ReactNode } from "react";
import type {
  DataDictionary,
  FileAdapter,
  ValueLabelSet,
} from "../../../lib/fileWorkspaceClient";
import { copyText } from "../../../lib/clipboard";
import { plural } from "../../../lib/format";
import { couldnt } from "../../../lib/workbenchError";
import {
  Button,
  Fact,
  Facts,
  Notice,
  SegmentedControl,
  Spinner,
  TextField,
  Tooltip,
} from "../../../ui";
import {
  useViewerControlSize,
  VIEWER_INPUT,
  ViewerToolbar,
} from "../PaneTools";
import TableViewer from "./TableViewer";

type View = "variables" | "rows";

/** Value labels shown per set; the dictionary lists up to 50. */
const SHOWN_LABELS = 12;

/** The header line: what kind of file, and how many rows and variables. */
function summary(dictionary: DataDictionary) {
  if (dictionary.format === "parquet")
    return [
      "Parquet",
      plural(dictionary.rows, "row"),
      plural(dictionary.variableCount, "column"),
    ].join(" · ");
  return [
    dictionary.release ? `Stata ${dictionary.release}` : "Stata",
    plural(dictionary.rows, "observation"),
    plural(dictionary.variableCount, "variable"),
  ].join(" · ");
}

function labelText(set: ValueLabelSet, limit: number) {
  const shown = set.labels
    .slice(0, limit)
    .map((entry) => `${entry.value} ${entry.label}`);
  const more = set.labels.length - shown.length + (set.omitted ?? 0);
  return `${shown.join(" · ")}${more > 0 ? ` · and ${more.toLocaleString()} more` : ""}`;
}

interface Props {
  adapter: FileAdapter;
  path: string;
  /** Changes when the file does. */
  version: string;
  /** Shown under the reason when the file cannot be read. */
  fallback: ReactNode;
}

export default function DataViewer(props: Props) {
  // Another file starts on its own variables.
  return (
    <DataFile key={JSON.stringify([props.adapter.id, props.path])} {...props} />
  );
}

function DataFile({ adapter, path, version, fallback }: Props) {
  const [dictionary, setDictionary] = useState<DataDictionary | null>(null);
  const [error, setError] = useState("");
  const [query, setQuery] = useState("");
  const [view, setView] = useState<View>("variables");
  const size = useViewerControlSize();
  useEffect(() => {
    let live = true;
    setError("");
    if (!adapter.dictionary) {
      setError("This data file can’t be read here.");
      return;
    }
    adapter.dictionary(path).then(
      (value) => live && setDictionary(value),
      (e) => {
        if (!live) return;
        setDictionary(null);
        setError(couldnt("read this data file", e));
      },
    );
    return () => {
      live = false;
    };
  }, [adapter, path, version]);
  if (error)
    return (
      <>
        <Notice tone="error" role="alert" className="file-pane-notice">
          {error}
        </Notice>
        {fallback}
      </>
    );
  if (!dictionary) return <Spinner label={`Opening ${path}…`} />;
  const rows = dictionary.rowsReadable && Boolean(adapter.table);
  const facts = [
    dictionary.label,
    dictionary.timestamp && `Saved ${dictionary.timestamp}`,
    dictionary.writtenBy && `Written by ${dictionary.writtenBy}`,
  ].filter(Boolean);
  return (
    <div className="file-table">
      <ViewerToolbar label="Data file">
        {rows && (
          <SegmentedControl<View>
            size={size}
            label="Show"
            value={view}
            onChange={setView}
            options={[
              { value: "variables", label: "Variables" },
              { value: "rows", label: "Rows" },
            ]}
          />
        )}
        <span>{summary(dictionary)}</span>
      </ViewerToolbar>
      {facts.length > 0 && <p className="file-status">{facts.join(" · ")}</p>}
      {view === "rows" && rows ? (
        <TableViewer adapter={adapter} path={path} version={version} />
      ) : (
        <Variables
          dictionary={dictionary}
          path={path}
          query={query}
          setQuery={setQuery}
        />
      )}
    </div>
  );
}

function Variables({
  dictionary,
  path,
  query,
  setQuery,
}: {
  query: string;
  setQuery: (value: string) => void;
  dictionary: DataDictionary;
  path: string;
}) {
  const size = useViewerControlSize();
  const stata = dictionary.format === "stata";
  const term = query.trim().toLowerCase();
  const matches = (text?: string) => text?.toLowerCase().includes(term);
  // Search each set once, including entries beyond the short display preview.
  const sets = new Map(
    dictionary.valueLabels.map((set) => {
      const hits = term
        ? set.labels.filter(({ value, label }) => matches(`${value} ${label}`))
        : [];
      return [
        set.name,
        {
          preview: labelText(set, SHOWN_LABELS),
          hits: hits.map(({ value, label }) => `${value} ${label}`).join(" · "),
          omitted: set.omitted,
        },
      ];
    }),
  );
  const omitted = dictionary.valueLabels.reduce(
    (sum, set) => sum + (set.omitted ?? 0),
    0,
  );
  const rows = dictionary.variables.flatMap((variable, index) => {
    const set = variable.valueLabels
      ? sets.get(variable.valueLabels)
      : undefined;
    return !term ||
      matches(variable.name) ||
      matches(variable.label) ||
      matches(variable.valueLabels) ||
      set?.hits
      ? [{ variable, index, set }]
      : [];
  });
  const hidden = dictionary.variableCount - dictionary.variables.length;
  const noun = stata ? "variable" : "column";
  const searchLabel = stata
    ? "Search names, labels and value labels"
    : "Search column names";
  return (
    <>
      <ViewerToolbar label={stata ? "Variables" : "Columns"}>
        <TextField
          type="search"
          hideLabel
          label={searchLabel}
          className="file-data-search"
          inputClassName={VIEWER_INPUT[size]}
          placeholder={searchLabel}
          value={query}
          onChange={(event) => setQuery(event.target.value)}
        />
        {query && (
          <Button size={size} variant="quiet" onClick={() => setQuery("")}>
            Clear
          </Button>
        )}
        <span role="status">
          {term && (rows.length ? plural(rows.length, noun) : "No matches.")}
        </span>
      </ViewerToolbar>
      {(omitted > 0 || dictionary.notes.length > 0 || hidden > 0) && (
        <div className="file-status">
          {omitted > 0 && (
            <p role="note">
              {plural(omitted, "value label")} omitted from search.
            </p>
          )}
          {hidden > 0 && (
            <p role="note">
              Showing the first {plural(dictionary.variables.length, noun)} of{" "}
              {dictionary.variableCount.toLocaleString()}.
            </p>
          )}
          {dictionary.notes.map((note) => (
            <p role="note" key={note}>
              {note}
            </p>
          ))}
        </div>
      )}
      <div className="file-table-scroll" tabIndex={0} key={term}>
        <table
          className="ui-table"
          aria-label={`${stata ? "Variables" : "Columns"}: ${path}`}
        >
          <thead>
            <tr>
              <th scope="col">#</th>
              <th scope="col">Name</th>
              {stata && <th scope="col">Label</th>}
              <th scope="col">Type</th>
              {stata && <th scope="col">Format</th>}
              {stata && <th scope="col">Value labels</th>}
            </tr>
          </thead>
          <tbody>
            {rows.map(({ variable, index, set }) => (
              <tr key={variable.name}>
                <th scope="row">{index + 1}</th>
                <td>
                  <Tooltip label="Copy name">
                    <button
                      className="file-data-copy"
                      type="button"
                      aria-label={`Copy name ${variable.name}`}
                      onClick={() =>
                        void copyText(variable.name, variable.name)
                      }
                    >
                      {variable.name}
                    </button>
                  </Tooltip>
                </td>
                {stata && (
                  <td
                    className={term ? "file-data-hits" : undefined}
                    title={variable.label}
                    data-missing={!variable.label}
                  >
                    {variable.label ?? ""}
                  </td>
                )}
                <td>{variable.storageType}</td>
                {stata && <td>{variable.displayFormat ?? ""}</td>}
                {stata && (
                  <td title={set?.preview}>
                    {variable.valueLabels ?? ""}
                    {term && set?.hits && (
                      <div className="file-data-hits">{set.hits}</div>
                    )}
                    {term && !!set?.omitted && (
                      <div className="text-ink-muted">
                        {plural(set.omitted, "value label")} omitted
                      </div>
                    )}
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
        {!term && dictionary.valueLabels.length > 0 && (
          <section className="file-data-labels" aria-label="Value labels">
            <h3>Value labels</h3>
            <Facts>
              {dictionary.valueLabels.map((set) => (
                <Fact key={set.name} label={set.name}>
                  {labelText(set, SHOWN_LABELS)}
                </Fact>
              ))}
            </Facts>
          </section>
        )}
      </div>
    </>
  );
}
