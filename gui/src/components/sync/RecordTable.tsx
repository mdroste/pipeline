// A record as a researcher reads it: named fields and their text, never JSON.
// Dropbox sync shows one copy of a record; an import shows two side by side.
import { dateTimeLabel } from "../../lib/time";

/** Bookkeeping that never describes what an item says. */
const HIDDEN_FIELDS = new Set([
  "id",
  "workspaceId",
  "parentId",
  "revision",
  "createdAt",
  "updatedAt",
  "importedFrom",
  "importedStatus",
  "freshness",
  "staleReason",
  "textReference",
  "storageReference",
  "artifactId",
  "compiledArtifactId",
  "currentRevisionId",
  "paperId",
  "sessionId",
  "profileId",
]);

const TIMESTAMP = /^\d{4}-\d\d-\d\dT\d\d:\d\d/;

/** A stored field's name without its storage form: `body_json` is `body`. */
const fieldName = (key: string) =>
  key
    .replace(/_json$/, "")
    .replace(/_([a-z])/g, (_, letter: string) => letter.toUpperCase());

function fieldLabel(name: string) {
  const words = name
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replaceAll("_", " ")
    .toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** A record's fields that say something, under their plain names. */
const shownEntries = (value: object) =>
  Object.entries(value)
    .map(([key, child]) => [fieldName(key), child as unknown] as const)
    .filter(([name]) => !HIDDEN_FIELDS.has(name));

function text(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string")
    return TIMESTAMP.test(value) ? dateTimeLabel(value) || value : value;
  if (typeof value === "number" || typeof value === "boolean")
    return String(value);
  if (Array.isArray(value)) return value.map(text).filter(Boolean).join("; ");
  return shownEntries(value)
    .map(([name, child]) => `${fieldLabel(name)}: ${text(child)}`)
    .join("; ");
}

/** An item's readable fields. A record's own content sits under `body`. */
export function recordFields(value: unknown): Map<string, string> {
  const out = new Map<string, string>();
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    out.set("Content", text(value));
    return out;
  }
  for (const [name, child] of shownEntries(value)) {
    if (name !== "body") out.set(fieldLabel(name), text(child));
    else if (child && typeof child === "object")
      for (const [inner, nested] of shownEntries(child))
        out.set(fieldLabel(inner), text(nested));
    else out.set("Text", text(child));
  }
  return out;
}

export interface RecordRow {
  name: string;
  /** The field's text in each copy, in the order of `columns`. */
  values: string[];
}

/** Fields down, copies across. Long text scrolls inside its own cell. */
export default function RecordTable({
  columns,
  rows,
}: {
  columns: string[];
  rows: RecordRow[];
}) {
  return (
    <table className="ui-table table-fixed">
      <thead>
        <tr>
          <th scope="col" className="w-1/5">
            Field
          </th>
          {columns.map((column) => (
            <th key={column} scope="col">
              {column}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {rows.map((row) => (
          <tr key={row.name}>
            <th scope="row">{row.name}</th>
            {row.values.map((value, index) => (
              <td key={columns[index]}>
                <div className="max-h-40 overflow-auto whitespace-pre-wrap break-words">
                  {value || "—"}
                </div>
              </td>
            ))}
          </tr>
        ))}
      </tbody>
    </table>
  );
}
