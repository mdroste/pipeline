// Explicitly scoped to the rows in the viewer. Preserve original row numbers,
// raw values, clipping flags and extended missing codes through every sort.
import { useMemo, useState } from "react";
import type { FileTable } from "../../../lib/fileWorkspaceClient";
import Button from "../../../ui/Button";
import PaneToolbar from "../../../ui/PaneToolbar";
import Select from "../../../ui/Select";
import TextField from "../../../ui/TextField";
import { useViewerControlSize, VIEWER_INPUT } from "../PaneTools";

type Filter = "contains" | "equals" | "above" | "below" | "missing" | "present";
type Sort = "original" | "ascending" | "descending";
export interface Query {
  column: number;
  filter: Filter;
  text: string;
  sort: Sort;
}
const FILTERS: { value: Filter; label: string }[] = [
  { value: "contains", label: "Contains" },
  { value: "equals", label: "Equals" },
  { value: "above", label: "Greater than" },
  { value: "below", label: "Less than" },
  { value: "missing", label: "Missing" },
  { value: "present", label: "Nonmissing" },
];
const SORTS: { value: Sort; label: string }[] = [
  { value: "original", label: "File order" },
  { value: "ascending", label: "Ascending" },
  { value: "descending", label: "Descending" },
];
const initial: Query = {
  column: 0,
  filter: "contains",
  text: "",
  sort: "original",
};
const numeric = (value: string) =>
  /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i.test(value.trim()) &&
  Number.isFinite(Number(value))
    ? Number(value)
    : null;
/** An index column, or one beside the table, may have no name. */
const columnName = (table: FileTable, column: number) =>
  table.columns[column] || "Column " + (column + 1);
const number = (value: number) =>
  value.toLocaleString(undefined, { maximumSignificantDigits: 6 });
export function explore(table: FileTable, q: Query) {
  const { column, filter, text, sort } = q;
  const clipped = new Set(
    table.preview?.clipped.filter(([, c]) => c === column).map(([r]) => r),
  );
  const codes = new Map(
    table.missingCodes
      ?.filter((cell) => cell.column === column)
      .map((cell) => [cell.row, cell.code]),
  );
  const labels = table.valueLabels?.[column];
  const query = text.toLowerCase();
  const threshold = numeric(text);
  const items = table.rows
    .map((row, index) => {
      const value = row[column] ?? "";
      const code = codes.get(index);
      const missing = code !== undefined || !value.trim();
      const shortened = clipped.has(table.start + index);
      const num = missing || shortened ? null : numeric(value);
      const raw = code ?? value;
      return {
        index,
        raw,
        label: labels?.[raw] ?? "",
        num,
        missing,
        shortened,
      };
    })
    .filter(({ missing, num, raw, label }) => {
      switch (filter) {
        case "missing":
          return missing;
        case "present":
          return !missing;
        case "above":
          return num !== null && threshold !== null && num > threshold;
        case "below":
          return num !== null && threshold !== null && num < threshold;
        case "equals":
          return raw === text || (!!label && label === text);
        default:
          return (
            raw.toLowerCase().includes(query) ||
            label.toLowerCase().includes(query)
          );
      }
    });
  const values = items.flatMap((item) => (item.num === null ? [] : [item.num]));
  const missing = items.filter((i) => i.missing).length;
  const excluded = items.length - values.length - missing;
  if (sort !== "original") {
    const direction = sort === "ascending" ? 1 : -1;
    const collator = new Intl.Collator(undefined, { numeric: true });
    // Text comes after the numbers in both directions, as missing cells come
    // last, so either end of the numbers is at the top.
    items.sort(
      (a, b) =>
        Number(a.missing) - Number(b.missing) ||
        Number(a.num === null) - Number(b.num === null) ||
        direction *
          (a.num !== null && b.num !== null
            ? a.num - b.num
            : collator.compare(a.raw, b.raw)),
    );
  }
  let mean = 0,
    m2 = 0;
  values.forEach((v, i) => {
    const delta = v - mean;
    mean += delta / (i + 1);
    m2 += delta * (v - mean);
  });
  const n = values.length;
  const min = n ? Math.min(...values) : 0,
    max = n ? Math.max(...values) : 0;
  const k = min === max ? 1 : Math.min(16, Math.ceil(Math.sqrt(n)));
  // Scale the range before subtraction so opposite extreme values still bin.
  const scale = Math.max(Math.abs(min), Math.abs(max)) || 1;
  const low = min / scale;
  const width = (max / scale - low) / k;
  const bins = Array.from({ length: k }, (_, i) => ({
    count: 0,
    label: width
      ? number(i === 0 ? min : (low + i * width) * scale) +
        " – " +
        number(i === k - 1 ? max : (low + (i + 1) * width) * scale)
      : number(min),
  }));
  for (const v of values)
    bins[width ? Math.min(k - 1, Math.floor((v / scale - low) / width)) : 0]
      .count++;
  const counts = new Map<string, number>();
  if (!n)
    for (const { missing, raw, label, shortened } of items) {
      if (missing || shortened) continue;
      const key = label ? label + " (" + raw + ")" : raw;
      counts.set(key, (counts.get(key) ?? 0) + 1);
    }
  const categories = [...counts]
    .sort((a, b) => b[1] - a[1])
    .slice(0, 10)
    .map(([label, count]) => ({ label, count }));
  return {
    indices: items.map((i) => i.index),
    n,
    missing,
    excluded,
    min,
    max,
    mean,
    sd: n > 1 ? Math.sqrt(m2 / (n - 1)) : null,
    bars: n ? bins : categories,
  };
}

export function scatterPairs(
  table: FileTable,
  indices: number[],
  x: number,
  y: number,
) {
  const skipped = new Set(
    table.preview?.clipped.map(([row, column]) => row + "-" + column),
  );
  const missing = new Set(
    table.missingCodes?.map((cell) => cell.row + "-" + cell.column),
  );
  const read = (row: number, col: number) =>
    skipped.has(table.start + row + "-" + col) || missing.has(row + "-" + col)
      ? null
      : numeric(table.rows[row][col] ?? "");
  return indices.flatMap((row) => {
    const a = read(row, x),
      b = read(row, y);
    return a === null || b === null ? [] : [{ a, b }];
  });
}
function axis(values: number[]) {
  const min = Math.min(...values),
    max = Math.max(...values);
  const scale = Math.max(Math.abs(min), Math.abs(max)) || 1;
  const width = max / scale - min / scale;
  return {
    min: number(min),
    max: number(max),
    fraction: (value: number) =>
      width ? (value / scale - min / scale) / width : 0.5,
  };
}
function Scatter({
  table,
  indices,
  x,
  y,
}: {
  table: FileTable;
  indices: number[];
  x: number;
  y: number;
}) {
  const points = scatterPairs(table, indices, x, y);
  if (!points.length) return <p>No complete numeric pairs in these rows.</p>;
  const a = axis(points.map((p) => p.a)),
    b = axis(points.map((p) => p.b));
  const label =
    columnName(table, y) +
    " against " +
    columnName(table, x) +
    " · " +
    points.length +
    " pairs";
  const dots = points
    .map(
      (p) =>
        "M" +
        (5 + 290 * a.fraction(p.a)).toFixed(1) +
        " " +
        (105 - 100 * b.fraction(p.b)).toFixed(1) +
        "h0.1",
    )
    .join("");
  return (
    <figure className="min-w-52 max-w-96 flex-1">
      <figcaption>{label}</figcaption>
      <div className="flex gap-1">
        <div className="flex flex-col justify-between text-ink-muted">
          <span>{b.max}</span>
          <span>{b.min}</span>
        </div>
        <div className="flex-1">
          <svg
            role="img"
            aria-label={label}
            viewBox="0 0 300 110"
            className="w-full border-b border-l border-line"
          >
            <path
              d={dots}
              fill="none"
              stroke="currentColor"
              strokeWidth={points.length > 500 ? 1.5 : 3}
              strokeLinecap="round"
              opacity=".7"
            />
          </svg>
          <div className="flex justify-between text-ink-muted">
            <span>{a.min}</span>
            <span>{a.max}</span>
          </div>
        </div>
      </div>
    </figure>
  );
}
export function useExplore(table: FileTable | null) {
  const size = useViewerControlSize();
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState(initial);
  const [other, setOther] = useState(-1);
  const column =
    table && query.column < table.columns.length ? query.column : 0;
  const y =
    other !== column && table && other < table.columns.length ? other : -1;
  const result = useMemo(
    () => (open && table ? explore(table, { ...query, column }) : null),
    [open, table, query, column],
  );
  const update = (patch: Partial<Query>) =>
    setQuery((old) => ({ ...old, ...patch }));
  const peak = Math.max(1, ...(result?.bars.map((b) => b.count) ?? []));
  return {
    button: table?.columns.length ? (
      <Button
        size={size}
        variant="quiet"
        pressed={open}
        onClick={() => setOpen(!open)}
      >
        Explore loaded rows
      </Button>
    ) : null,
    rows: result?.indices ?? table?.rows.map((_, i) => i) ?? [],
    panel: result && table && (
      <section
        className="max-h-[45%] shrink-0 overflow-auto border-b border-line bg-surface text-ui-meta"
        aria-label="Explore loaded rows"
      >
        <PaneToolbar plain>
          <strong>
            Loaded rows only · {result.indices.length} of {table.rows.length}{" "}
            match
          </strong>
          <Select
            size={size}
            className="max-w-44"
            label="Explore column"
            value={String(column)}
            onChange={(value) =>
              setQuery({ ...initial, column: Number(value) })
            }
            options={table.columns.map((_, i) => ({
              value: String(i),
              label: columnName(table, i),
            }))}
          />
          <Select
            size={size}
            label="Filter condition"
            value={query.filter}
            onChange={(filter) => update({ filter })}
            options={FILTERS}
          />
          {!["missing", "present"].includes(query.filter) && (
            <TextField
              type="search"
              hideLabel
              label="Filter value"
              className="w-32"
              inputClassName={VIEWER_INPUT[size]}
              placeholder="Filter value"
              value={query.text}
              onChange={(e) => update({ text: e.target.value })}
            />
          )}
          <Select
            size={size}
            label="Sort rows"
            value={query.sort}
            onChange={(sort) => update({ sort })}
            options={SORTS}
          />
          {table.columns.length > 1 && (
            <Select
              size={size}
              className="max-w-44"
              label="Scatter against"
              value={String(y)}
              onChange={(value) => setOther(Number(value))}
              options={[
                { value: "-1", label: "Scatter against…" },
                ...table.columns.flatMap((_, i) =>
                  i === column
                    ? []
                    : [
                        {
                          value: String(i),
                          label: columnName(table, i),
                        },
                      ],
                ),
              ]}
            />
          )}
          <Button
            size={size}
            variant="quiet"
            onClick={() => {
              setOther(-1);
              setQuery({ ...initial, column });
            }}
          >
            Reset
          </Button>
        </PaneToolbar>
        <div className="flex flex-wrap items-center gap-4 px-3 py-2">
          <div className="space-y-1 tabular-nums">
            <p>
              Missing {result.missing}{" "}
              {result.indices.length > 0 &&
                "(" +
                  number((100 * result.missing) / result.indices.length) +
                  "%)"}{" "}
              · Numeric {result.n}
            </p>
            {result.n > 0 && (
              <>
                <p>
                  Mean {number(result.mean)} · Sample SD{" "}
                  {result.sd === null ? "—" : number(result.sd)}
                </p>
                <p>
                  Min {number(result.min)} · Max {number(result.max)}
                </p>
              </>
            )}
            <p className="text-ink-muted">
              Stored values · blanks count as missing
              {result.excluded > 0
                ? " · " + result.excluded + " text or clipped"
                : ""}
            </p>
          </div>
          {y >= 0 ? (
            <Scatter table={table} indices={result.indices} x={column} y={y} />
          ) : (
            result.bars.length > 0 && (
              <figure className="min-w-48 max-w-96 flex-1">
                <figcaption>
                  {result.n ? "Histogram" : "Most frequent values"} ·{" "}
                  {columnName(table, column)}
                </figcaption>
                <div
                  className="flex h-16 items-end gap-1"
                  role="img"
                  aria-label={result.bars
                    .map((b) => b.label + " · " + b.count)
                    .join(", ")}
                >
                  {result.bars.map((bar, index) => (
                    <div
                      className="flex-1 rounded-t-ui-xs"
                      style={{
                        height: (100 * bar.count) / peak + "%",
                        background: "var(--ui-accent)",
                      }}
                      title={bar.label + " · " + bar.count}
                      key={index}
                    />
                  ))}
                </div>
                <div className="flex justify-between gap-1 text-ink-muted">
                  {result.bars.map((bar, i) =>
                    !result.n || i === 0 || i === result.bars.length - 1 ? (
                      <span className="truncate" key={i} title={bar.label}>
                        {bar.label}
                      </span>
                    ) : null,
                  )}
                </div>
              </figure>
            )
          )}
        </div>
      </section>
    ),
  };
}
