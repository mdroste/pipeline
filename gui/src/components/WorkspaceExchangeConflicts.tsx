import { appEvents } from "../lib/appEvents";
import { releaseClient } from "../lib/workbench/releaseClient";
import type { ExchangeConflict } from "../lib/workbench/releaseTypes";
import { confirmDialog } from "./DialogService";
import { Button } from "../ui";

/** One item of each exchanged kind, as researchers know it. */
const KIND_LABELS: Record<string, string> = {
  note: "Research note",
  paper: "Paper",
  source: "Source",
  execution: "Run",
  claim: "Claim",
  evidence: "Evidence",
  task: "Task",
  anchor: "Saved selection",
  response: "Finding or referee response",
  theory: "Theory note",
  check: "Theory check",
  direction: "Research direction",
  experiment: "Experiment",
  specification: "Specification",
  binding: "Result link",
  series: "Result series",
  literature: "Literature note",
  bibliography: "Bibliography entry",
  build: "Build configuration",
  checkpoint: "Captured edit",
  application: "Accepted edit",
};

const RELATION_LABELS: Record<string, string> = {
  sender_older:
    "Older than the version you last received from this sender. Taking it would undo the sender's later changes.",
  no_shared_version:
    "No earlier version from this sender is known here, so compare both copies.",
  both_changed: "Changed here and by the sender since you last exchanged it.",
};

const SETTLED_LABELS: Record<string, string> = {
  kept_local: "Kept yours",
  took_imported: "Took the imported copy",
};

const CANNOT_TAKE =
  "Papers, sources, runs, claims and evidence can't be replaced. Keep yours, or import the package into a new project.";

/** Bookkeeping that never describes what an item says. */
const HIDDEN_FIELDS = new Set([
  "id",
  "workspaceId",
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
  "paperId",
  "sessionId",
  "profileId",
]);

function fieldLabel(key: string) {
  const words = key
    .replace(/([a-z0-9])([A-Z])/g, "$1 $2")
    .replaceAll("_", " ")
    .toLowerCase();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

function text(value: unknown): string {
  if (value === null || value === undefined) return "";
  if (typeof value === "string") return value;
  if (typeof value === "number" || typeof value === "boolean")
    return String(value);
  if (Array.isArray(value)) return value.map(text).filter(Boolean).join("; ");
  return Object.entries(value as Record<string, unknown>)
    .filter(([key]) => !HIDDEN_FIELDS.has(key))
    .map(([key, child]) => `${fieldLabel(key)}: ${text(child)}`)
    .join("; ");
}

/** An item's readable fields. A record's own content sits under `body`. */
function fields(value: unknown): Map<string, string> {
  const out = new Map<string, string>();
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    out.set("Content", text(value));
    return out;
  }
  for (const [key, child] of Object.entries(value as Record<string, unknown>)) {
    if (HIDDEN_FIELDS.has(key)) continue;
    if (key === "body" && child && typeof child === "object") {
      for (const [inner, nested] of Object.entries(
        child as Record<string, unknown>,
      )) {
        if (!HIDDEN_FIELDS.has(inner)) out.set(fieldLabel(inner), text(nested));
      }
    } else {
      out.set(key === "body" ? "Text" : fieldLabel(key), text(child));
    }
  }
  return out;
}

/** The fields whose readable text differs between the two copies. */
function differences(local: unknown, imported: unknown) {
  const mine = fields(local);
  const theirs = fields(imported);
  const names = [...new Set([...mine.keys(), ...theirs.keys()])];
  return names
    .map((name) => ({
      name,
      local: mine.get(name) ?? "",
      imported: theirs.get(name) ?? "",
    }))
    .filter((row) => row.local !== row.imported);
}

function Comparison({ conflict }: { conflict: ExchangeConflict }) {
  const rows = differences(conflict.local, conflict.imported);
  return (
    <details className="w-full">
      <summary className="cursor-pointer">Compare</summary>
      {rows.length ? (
        <table className="mt-1 w-full table-fixed border-collapse">
          <thead>
            <tr className="text-left text-ink-muted">
              <th className="w-1/5 pr-2 font-medium">Field</th>
              <th className="pr-2 font-medium">Yours</th>
              <th className="font-medium">Imported</th>
            </tr>
          </thead>
          <tbody>
            {rows.map((row) => (
              <tr key={row.name} className="border-t align-top">
                <th scope="row" className="pr-2 text-left font-normal">
                  {row.name}
                </th>
                <td className="pr-2">
                  <div className="max-h-40 overflow-auto whitespace-pre-wrap break-words">
                    {row.local || "—"}
                  </div>
                </td>
                <td>
                  <div className="max-h-40 overflow-auto whitespace-pre-wrap break-words">
                    {row.imported || "—"}
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <p className="mt-1 text-ink-muted">
          The copies differ only in details Pipeline keeps for itself.
        </p>
      )}
    </details>
  );
}

const heading = (c: ExchangeConflict) =>
  `${KIND_LABELS[c.objectKind] ?? "Item"}${c.title ? `: ${c.title}` : ""}`;

interface Props {
  workspaceId: string;
  conflicts: ExchangeConflict[];
  busy: boolean;
  onAction: (action: () => Promise<void>) => void;
  onChanged: () => Promise<void>;
}

/** Open import questions, with settled ones folded away below them. */
export default function WorkspaceExchangeConflicts({
  workspaceId,
  conflicts,
  busy,
  onAction,
  onChanged,
}: Props) {
  const open = conflicts.filter((c) => c.state === "open");
  const settled = conflicts.filter((c) => c.state !== "open");
  if (!conflicts.length) return null;

  const resolve = (c: ExchangeConflict, take: boolean) =>
    onAction(async () => {
      if (
        take &&
        c.relation === "sender_older" &&
        !(await confirmDialog(
          `The imported copy of “${c.title || KIND_LABELS[c.objectKind] || "this item"}” is older than the version you last received from this sender. Taking it replaces your copy and undoes the sender's later changes. Your current version stays in the item's history.`,
          { title: "Take the older copy?", confirmLabel: "Take imported" },
        ))
      )
        return;
      await releaseClient.resolveExchangeConflict(workspaceId, c.id, take);
      if (take) appEvents.emit("project-notes-changed", { workspaceId });
      await onChanged();
    });

  return (
    <div className="mt-2 rounded border p-2 text-xs">
      {open.length > 0 && (
        <p className="font-medium">Import conflicts awaiting review</p>
      )}
      {open.map((c) => {
        const cannotTake = c.canTake === false;
        const reason = `conflict-${c.id}-reason`;
        return (
          <div
            key={c.id}
            className="mt-1 flex flex-wrap items-center gap-2 border-t pt-1"
          >
            <div className="min-w-0 flex-1">
              <p className="break-words font-medium">{heading(c)}</p>
              {c.relation && RELATION_LABELS[c.relation] && (
                <p
                  className={
                    c.relation === "sender_older"
                      ? "text-warning"
                      : "text-ink-muted"
                  }
                >
                  {RELATION_LABELS[c.relation]}
                </p>
              )}
              {cannotTake && (
                <p id={reason} className="text-ink-muted">
                  {CANNOT_TAKE}
                </p>
              )}
            </div>
            <Button size="sm" disabled={busy} onClick={() => resolve(c, false)}>
              Keep local
            </Button>
            <Button
              size="sm"
              disabled={busy || cannotTake}
              aria-describedby={cannotTake ? reason : undefined}
              onClick={() => resolve(c, true)}
            >
              Take imported
            </Button>
            <Comparison conflict={c} />
          </div>
        );
      })}
      {settled.length > 0 && (
        <details className={open.length ? "mt-2" : undefined}>
          <summary className="cursor-pointer text-ink-muted">
            Earlier import decisions ({settled.length})
          </summary>
          <ul className="mt-1 space-y-1">
            {settled.map((c) => (
              <li key={c.id} className="break-words">
                {heading(c)} · {SETTLED_LABELS[c.state] ?? c.state}
              </li>
            ))}
          </ul>
        </details>
      )}
    </div>
  );
}
