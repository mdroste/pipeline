import { useMemo } from "react";
import Notice from "../ui/Notice";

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
        error:
          "Couldn’t read a quoted field in this table. Check the source text.",
      };
    else field += char;
    if (row.length >= 60 || field.length > 64 * 1024)
      return {
        rows: [],
        truncated: true,
        error:
          "This table has more than 60 columns or a cell over 64 KB, so it can’t be previewed. Check the source text.",
      };
  }
  if (quoted)
    return {
      rows: [],
      truncated: false,
      error:
        "A quoted field continues past this part of the file. Check the source text or the next part.",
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
          {table.rows.length ? `Rows 1–${table.rows.length}` : "No rows."}
          {partial ? " of this part · Partial file" : ""}
          {table.truncated ? " · Preview limited to 200 rows" : ""}
        </p>
      )}
      {table.error ? (
        <>
          <Notice tone="warning">{table.error}</Notice>
          <pre className="mt-2 whitespace-pre-wrap break-words text-ui-meta">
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
            className="ui-table border-separate border-spacing-0"
          >
            <thead>
              <tr>
                {Array.from(
                  { length: Math.max(0, ...table.rows.map((r) => r.length)) },
                  (_, i) => (
                    <th
                      key={i}
                      scope="col"
                      className="sticky top-0 bg-surface pt-2"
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
                      className={
                        /^[+−-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?%?$/i.test(
                          value.trim(),
                        )
                          ? "num"
                          : "whitespace-pre-wrap"
                      }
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
