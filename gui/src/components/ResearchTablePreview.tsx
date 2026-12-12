import { useMemo } from "react";

// RFC-style quoted fields, including doubled quotes and embedded newlines.
// Preserve text values: never infer numeric units, dates, or missing values.
export function parseResearchTable(
  text: string,
  delimiter: string,
  limit = 200,
) {
  const rows: string[][] = [];
  let row: string[] = [],
    field = "",
    quoted = false,
    afterQuote = false;
  const cell = () => {
    row.push(field);
    field = "";
    afterQuote = false;
  };
  for (let i = 0; i < text.length; i++) {
    const char = text[i];
    if (quoted) {
      if (char === '"') {
        if (text[i + 1] === '"') {
          field += '"';
          i++;
        } else {
          quoted = false;
          afterQuote = true;
        }
      } else field += char;
    } else if (char === delimiter) {
      cell();
    } else if (char === "\n" || char === "\r") {
      if (char === "\r" && text[i + 1] === "\n") i++;
      cell();
      rows.push(row);
      row = [];
      if (rows.length >= limit)
        return { rows, truncated: i < text.length - 1, error: null };
    } else if (char === '"' && !field && !afterQuote) {
      quoted = true;
    } else if (afterQuote || char === '"')
      return {
        rows: [],
        truncated: false,
        error: "Malformed quoted field; inspect the source text.",
      };
    else field += char;
    if (row.length >= 60 || field.length > 64 * 1024)
      return {
        rows: [],
        truncated: true,
        error:
          "Table exceeds 60 columns or a 64 KiB cell; inspect the source text.",
      };
  }
  if (quoted)
    return {
      rows: [],
      truncated: false,
      error:
        "Incomplete quoted field; inspect the source text or next segment.",
    };
  if (field || row.length || afterQuote) {
    cell();
    rows.push(row);
  }
  return { rows, truncated: false, error: null };
}
export default function ResearchTablePreview({
  text,
  path,
  partial = false,
}: {
  partial?: boolean;
  text: string;
  path: string;
}) {
  const table = useMemo(
    () =>
      parseResearchTable(
        text,
        path.toLowerCase().endsWith(".tsv") ? "\t" : ",",
      ),
    [text, path],
  );
  return (
    <div className="min-h-0 min-w-0 max-w-full overflow-auto text-ui-label">
      <p className="mb-2 break-all font-medium">{path}</p>
      {!table.error && (
        <p className="mb-2 text-ui-meta text-ink-muted">
          {table.rows.length ? `Rows 1–${table.rows.length}` : "No rows"}
          {partial ? " of this segment · Partial file" : ""}
          {table.truncated ? " · Preview limited to 200 rows" : ""}
        </p>
      )}
      {table.error ? (
        <>
          <p className="text-xs text-warning">{table.error}</p>
          <pre className="mt-2 whitespace-pre-wrap break-words text-xs">
            {text}
          </pre>
        </>
      ) : (
        <div
          className="max-h-[60vh] overflow-auto"
          role="region"
          aria-label={"Preview of " + path}
          tabIndex={0}
        >
          <table
            aria-label="Research data preview"
            className="w-full border-separate border-spacing-0 text-ui-label"
          >
            <thead>
              <tr>
                {Array.from(
                  { length: Math.max(0, ...table.rows.map((r) => r.length)) },
                  (_, i) => (
                    <th
                      key={i}
                      scope="col"
                      className="sticky top-0 border-b border-line bg-surface px-3 py-2 text-left whitespace-nowrap text-ui-meta text-ink-muted"
                    >
                      Column {i + 1}
                    </th>
                  ),
                )}
              </tr>
            </thead>
            <tbody>
              {table.rows.map((row, i) => (
                <tr key={i}>
                  {row.map((value, j) => (
                    <td
                      key={j}
                      className={`whitespace-pre-wrap border-b border-line px-3 py-2 ${/^[+−-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?%?$/i.test(value.trim()) ? "text-right tabular-nums" : ""}`}
                    >
                      {value}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
