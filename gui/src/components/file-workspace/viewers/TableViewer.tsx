// Paged spreadsheet rows, or the loaded start of a CSV, TSV or Stata file. There
// is an explicit exploration mode scoped to the rows currently loaded.
import { useExplore } from "./ExploreTable";
import { useEffect, useRef, useState } from "react";
import type { FileAdapter, FileTable } from "../../../lib/fileWorkspaceClient";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import ReportIssueLink from "../../ReportIssueLink";
import { Button, Notice, Select, Spinner } from "../../../ui";

/** Load more stops here, so the page stays usable. */
const MAX_LOADED_ROWS = 10_000;

const count = (value: number, noun: string) =>
  `${value.toLocaleString()} ${noun}${value === 1 ? "" : "s"}`;

/** A Stata file's labels for the values on two pages, column by column. */
function mergedLabels(
  older: FileTable["valueLabels"],
  newer: FileTable["valueLabels"],
) {
  const merged = { ...older };
  for (const [column, labels] of Object.entries(newer ?? {}))
    merged[column] = { ...merged[column], ...labels };
  return merged;
}
/** Add the next page. A stale page must never reach this. */
function appended(table: FileTable, page: FileTable): FileTable {
  return {
    ...page,
    columns: table.columns,
    start: table.start,
    rows: [...table.rows, ...page.rows],
    missingCodes: [
      ...(table.missingCodes ?? []),
      ...(page.missingCodes ?? []).map((cell) => ({
        ...cell,
        row: cell.row + table.rows.length,
      })),
    ],
    valueLabels: mergedLabels(table.valueLabels, page.valueLabels),
    preview: page.preview && {
      ...page.preview,
      columnCount: Math.max(
        table.preview?.columnCount ?? 0,
        page.preview.columnCount,
      ),
      clipped: [...(table.preview?.clipped ?? []), ...page.preview.clipped],
      approximate:
        Boolean(table.preview?.approximate) || page.preview.approximate,
    },
  };
}
/** What the toolbar may say. A total appears only when the end was reached. */
function summary(table: FileTable, shownColumns: number) {
  const { preview, rows } = table;
  if (!preview) return "";
  if (preview.endReached && !preview.columnCount) return "This file is empty";
  const read = preview.endReached
    ? table.totalRows
      ? count(table.totalRows, "row")
      : "No rows"
    : rows.length
      ? `First ${count(rows.length, "row")}`
      : "No rows shown";
  const columns =
    preview.columnCount > shownColumns
      ? `${shownColumns.toLocaleString()} of ${count(preview.columnCount, "column")} shown`
      : count(preview.columnCount, "column");
  return `${read} · ${columns}`;
}

interface Props {
  adapter: FileAdapter;
  path: string;
  /** Changes when the file does. */
  version: string;
}

export default function TableViewer(props: Props) {
  // A different file starts with its own cursor; a new version of this
  // file keeps the current sheet and page whenever they still exist.
  return (
    <TablePages
      key={JSON.stringify([props.adapter.id, props.path])}
      {...props}
    />
  );
}

function TablePages({ adapter, path, version }: Props) {
  const [table, setTable] = useState<FileTable | null>(null);
  const exploration = useExplore(table);
  const cursor = useRef<{ sheet: string | null; start: number }>({
    sheet: null,
    start: 0,
  });
  const openedVersion = useRef<string | null>(null);
  const [notice, setNotice] = useState("");
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [moreError, setMoreError] = useState("");
  const [restarts, setRestarts] = useState(0);
  /** Each read from the top starts a new run. Only its run's pages are kept. */
  const run = useRef(0);
  const scroller = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const current = ++run.current;
    setError("");
    setMoreError("");
    setLoading(true);
    const { sheet, start } = cursor.current;
    const changed =
      openedVersion.current !== null && openedVersion.current !== version;
    const read = async () => {
      if (!adapter.table) throw new Error("Open it externally instead.");
      let value: FileTable;
      let message = "";
      try {
        value = await adapter.table(path, sheet, start);
      } catch (cause) {
        if (!changed || !sheet || current !== run.current) throw cause;
        // Only recover if the new sheet list confirms the sheet is gone.
        // A damaged but still-present worksheet must show its read error.
        const first = await adapter.table(path, null, 0);
        if (first.sheets.includes(sheet)) throw cause;
        value = first;
        message = `Worksheet ${sheet} is no longer in this file. Showing ${first.sheet ?? "the first worksheet"}.`;
      }
      if (current !== run.current) return;
      if (!value.preview && value.start > 0 && value.start >= value.totalRows) {
        value = await adapter.table(path, sheet, 0);
        message = "The worksheet has fewer rows. Showing its first page.";
      }
      if (current !== run.current) return;
      openedVersion.current = version;
      cursor.current = {
        sheet: sheet ? value.sheet : null,
        start: value.start,
      };
      setTable(value);
      setNotice(message);
      setLoading(false);
    };
    void read().catch((e) => {
      if (current !== run.current) return;
      setTable(null);
      setLoading(false);
      setError(`Couldn't read this table. ${workbenchErrorMessage(e)}`);
    });
    return () => {
      run.current++;
    };
  }, [adapter, path, version, restarts]);
  const goTo = (sheet: string | null, start: number) => {
    cursor.current = { sheet, start };
    setRestarts((value) => value + 1);
  };
  const loadMore = () => {
    const offset = table?.preview?.nextOffset ?? null;
    if (loading || !table?.preview || offset === null) return;
    const current = run.current;
    setLoading(true);
    setMoreError("");
    adapter
      .table?.(path, null, table.start + table.rows.length, {
        offset,
        stamp: table.preview.stamp,
      })
      .then(
        (page) => {
          if (current !== run.current) return;
          setTable((old) => old && appended(old, page));
          setLoading(false);
          // The button is about to go, so keep the keyboard in the table.
          if ((page.preview?.nextOffset ?? null) === null)
            scroller.current?.focus({ preventScroll: true });
        },
        (e) => {
          if (current !== run.current) return;
          setLoading(false);
          if ((e as { code?: unknown } | null)?.code === "file_changed")
            setRestarts((value) => value + 1);
          else
            setMoreError(
              `Couldn't load more rows. ${workbenchErrorMessage(e)}`,
            );
        },
      );
  };
  if (error)
    return (
      <Notice
        tone="error"
        role="alert"
        className="file-pane-notice"
        action={
          <Button size="sm" onClick={() => goTo(null, 0)}>
            Retry
          </Button>
        }
      >
        {error}
        <ReportIssueLink />
      </Notice>
    );
  if (!table) return <Spinner label="Reading table…" />;
  const last = Math.min(table.totalRows, table.start + table.rows.length);
  const { preview } = table;
  // A delimited file's rows can differ in length. Each row fills the widest one,
  // so a cell that is not in the file reads as missing, not as an empty cell.
  const width = preview
    ? table.rows.reduce(
        (widest, row) => Math.max(widest, row.length),
        table.columns.length,
      )
    : table.columns.length;
  const shown = (row: (string | null)[]) =>
    preview
      ? Array.from({ length: width }, (_, column) => row[column] ?? null)
      : row;
  const clipped = new Set(
    preview?.clipped.map(([row, column]) => `${row}:${column}`),
  );
  // A Stata file says which kind of missing a cell is (`.`, `.a`) and may
  // name a stored value. The label is shown; the stored value is in its title.
  const codes = new Map(
    table.missingCodes?.map((cell) => [
      `${cell.row}:${cell.column}`,
      cell.code,
    ]),
  );
  const cell = (value: string | null, row: number, column: number) => {
    const code = value === null ? codes.get(`${row}:${column}`) : undefined;
    const stored = value ?? code;
    const label =
      stored === undefined ? undefined : table.valueLabels?.[column]?.[stored];
    if (label !== undefined)
      return { text: label, title: `${label} (stored as ${stored})` };
    return {
      text: stored ?? "·",
      title: preview ? (value ?? undefined) : undefined,
    };
  };
  const marker = (
    <span
      className="file-table-clipped"
      title="Cell preview shortened. Open the file externally to read the full value."
    >
      Clipped
    </span>
  );
  const atLimit = table.rows.length >= MAX_LOADED_ROWS;
  const canLoadMore = (preview?.nextOffset ?? null) !== null && !atLimit;
  const blocked = preview && !preview.endReached && preview.nextOffset === null;
  return (
    <div className="file-table">
      <div className="file-toolbar" role="toolbar" aria-label="Table view">
        {exploration.button}
        {table.sheets.length > 1 && (
          <Select
            size="sm"
            label="Worksheet"
            value={table.sheet ?? ""}
            onChange={(sheet) => goTo(sheet, 0)}
            options={table.sheets.map((name) => ({ value: name, label: name }))}
          />
        )}
        {preview ? (
          <>
            <span aria-live="polite">{summary(table, width)}</span>
            {canLoadMore && (
              <button aria-disabled={loading} onClick={loadMore}>
                Load more
              </button>
            )}
            {loading && <span className="file-table-note">Reading…</span>}
            {blocked && (
              <span className="file-table-note">
                The next row is too long to show here.
              </span>
            )}
            {atLimit && !blocked && !preview.endReached && (
              <span className="file-table-note">
                Open the file externally to see more rows.
              </span>
            )}
            {preview.approximate && (
              <span className="file-table-note">
                This file is not UTF-8, so some characters may be wrong.
              </span>
            )}
          </>
        ) : (
          <>
            <span>
              {table.totalRows.toLocaleString()} rows ·{" "}
              {table.columns.length.toLocaleString()} columns
            </span>
            <button
              disabled={table.start === 0}
              onClick={() =>
                goTo(
                  cursor.current.sheet,
                  Math.max(0, table.start - table.pageSize),
                )
              }
            >
              Previous
            </button>
            <span aria-live="polite">
              {table.rows.length
                ? `${(table.start + 1).toLocaleString()}–${last.toLocaleString()}`
                : "No rows"}
            </span>
            <button
              disabled={last >= table.totalRows}
              onClick={() =>
                goTo(cursor.current.sheet, table.start + table.pageSize)
              }
            >
              Next
            </button>
          </>
        )}
      </div>
      {exploration.panel}
      {notice && (
        <p role="status" className="file-table-note">
          {notice}
        </p>
      )}
      {moreError && (
        <Notice tone="error" role="alert" className="file-pane-notice">
          {moreError}
          <ReportIssueLink />
        </Notice>
      )}
      <div className="file-table-scroll" tabIndex={0} ref={scroller}>
        <table aria-label={`Table: ${path}`}>
          <thead>
            <tr>
              <th scope="col">#</th>
              {table.columns.map((column, index) => (
                <th key={index} scope="col" title={preview && column}>
                  {clipped.has(`null:${index}`) && marker}
                  {column}
                </th>
              ))}
              {Array.from(
                { length: width - table.columns.length },
                (_, index) => (
                  <th key={index} scope="col" aria-label="No header" />
                ),
              )}
            </tr>
          </thead>
          <tbody>
            {exploration.rows.map((index) => (
              <tr key={table.start + index}>
                <th scope="row">{table.start + index + 1}</th>
                {shown(table.rows[index]).map((value, column) => {
                  const { text, title } = cell(value, index, column);
                  return (
                    <td
                      key={column}
                      data-missing={value === null}
                      title={title}
                    >
                      {clipped.has(`${table.start + index}:${column}`) &&
                        marker}
                      {text}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
