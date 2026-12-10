// A Stata or Parquet file: what it declares about its variables, and a Stata
// file's rows a page at a time. The backend reads the header and variable
// lists without the data, so a file of any size opens at once.
import { useEffect, useState, type ReactNode } from "react";
import type {
  DataDictionary,
  DataVariable,
  FileAdapter,
  ValueLabelSet,
} from "../../../lib/fileWorkspaceClient";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import { SegmentedControl } from "../../../ui";
import TableViewer from "./TableViewer";

type View = "variables" | "rows";

/** Value labels shown per set; the dictionary lists up to 50. */
const SHOWN_LABELS = 12;

const count = (value: number, noun: string) =>
  `${value.toLocaleString()} ${noun}${value === 1 ? "" : "s"}`;

/** The header line: what kind of file, and how many rows and variables. */
function summary(dictionary: DataDictionary) {
  if (dictionary.format === "parquet")
    return [
      "Parquet",
      count(dictionary.rows, "row"),
      count(dictionary.variableCount, "column"),
    ].join(" · ");
  return [
    dictionary.release ? `Stata ${dictionary.release}` : "Stata",
    count(dictionary.rows, "observation"),
    count(dictionary.variableCount, "variable"),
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
  const [view, setView] = useState<View>("variables");
  useEffect(() => {
    let live = true;
    setError("");
    if (!adapter.dictionary) {
      setError("This data file cannot be read here.");
      return;
    }
    adapter.dictionary(path).then(
      (value) => live && setDictionary(value),
      (e) => {
        if (!live) return;
        setDictionary(null);
        setError(workbenchErrorMessage(e));
      },
    );
    return () => {
      live = false;
    };
  }, [adapter, path, version]);
  if (error)
    return (
      <>
        <p role="status" className="file-status">
          {error}
        </p>
        {fallback}
      </>
    );
  if (!dictionary) return <p className="file-status">Reading variables…</p>;
  const rows = dictionary.rowsReadable && Boolean(adapter.table);
  const facts = [
    dictionary.label,
    dictionary.timestamp && `Saved ${dictionary.timestamp}`,
    dictionary.writtenBy && `Written by ${dictionary.writtenBy}`,
  ].filter(Boolean);
  return (
    <div className="file-table file-data">
      <div className="file-data-header">
        {rows && (
          <SegmentedControl<View>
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
        {facts.length > 0 && (
          <span className="file-data-facts">{facts.join(" · ")}</span>
        )}
      </div>
      {view === "rows" && rows ? (
        <TableViewer adapter={adapter} path={path} version={version} />
      ) : (
        <Variables dictionary={dictionary} path={path} />
      )}
    </div>
  );
}

function Variables({
  dictionary,
  path,
}: {
  dictionary: DataDictionary;
  path: string;
}) {
  const stata = dictionary.format === "stata";
  const sets = new Map(dictionary.valueLabels.map((set) => [set.name, set]));
  const hidden = dictionary.variableCount - dictionary.variables.length;
  const noun = stata ? "variable" : "column";
  const labels = (variable: DataVariable) => {
    const set = variable.valueLabels ? sets.get(variable.valueLabels) : null;
    return set ? labelText(set, SHOWN_LABELS) : undefined;
  };
  return (
    <>
      {(dictionary.notes.length > 0 || hidden > 0) && (
        <div className="file-data-notes">
          {hidden > 0 && (
            <p role="note">
              Showing the first {count(dictionary.variables.length, noun)} of{" "}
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
      <div className="file-table-scroll" tabIndex={0}>
        <table aria-label={`${stata ? "Variables" : "Columns"}: ${path}`}>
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
            {dictionary.variables.map((variable, index) => (
              <tr key={variable.name}>
                <th scope="row">{index + 1}</th>
                <td title={variable.name}>{variable.name}</td>
                {stata && (
                  <td title={variable.label} data-missing={!variable.label}>
                    {variable.label ?? ""}
                  </td>
                )}
                <td>{variable.storageType}</td>
                {stata && <td>{variable.displayFormat ?? ""}</td>}
                {stata && (
                  <td title={labels(variable)}>{variable.valueLabels ?? ""}</td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
        {dictionary.valueLabels.length > 0 && (
          <section className="file-data-labels" aria-label="Value labels">
            <h3>Value labels</h3>
            <dl>
              {dictionary.valueLabels.map((set) => (
                <div key={set.name}>
                  <dt>{set.name}</dt>
                  <dd>{labelText(set, SHOWN_LABELS)}</dd>
                </div>
              ))}
            </dl>
          </section>
        )}
      </div>
    </>
  );
}
