import { appEvents } from "../lib/appEvents";
import { releaseClient } from "../lib/workbench/releaseClient";
import type { ExchangeConflict } from "../lib/workbench/releaseTypes";
import { confirmDialog } from "./DialogService";
import RecordTable, { recordFields } from "./sync/RecordTable";
import { Button, Fold, SectionHeading } from "../ui";

/** One item of each exchanged kind, as researchers know it. */
const KIND_LABELS: Record<string, string> = {
  note: "Research note",
  paper: "Paper",
  source: "Source",
  execution: "Run",
  claim: "Claim",
  evidence: "Evidence",
  task: "Action item",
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
    "Older than the version you last received from this sender. Using it would undo the sender’s later changes.",
  no_shared_version:
    "No earlier version from this sender is known here, so compare both copies.",
  both_changed: "Changed here and by the sender since you last exchanged it.",
};

const SETTLED_LABELS: Record<string, string> = {
  kept_local: "Kept mine",
  took_imported: "Used theirs",
};

const CANNOT_TAKE =
  "Papers, sources, runs, claims and evidence can’t be replaced. Choose Keep mine, or import the package into a new project.";

/** The fields whose readable text differs between the two copies. */
function differences({ local, imported }: ExchangeConflict) {
  const copies = [recordFields(local), recordFields(imported)];
  return [...new Set(copies.flatMap((copy) => [...copy.keys()]))]
    .map((name) => ({
      name,
      values: copies.map((copy) => copy.get(name) ?? ""),
    }))
    .filter(({ values: [mine, theirs] }) => mine !== theirs);
}

function Comparison({ conflict }: { conflict: ExchangeConflict }) {
  const rows = differences(conflict);
  return (
    <Fold title="Compare" className="w-full">
      {rows.length ? (
        <RecordTable columns={["Mine", "Theirs"]} rows={rows} />
      ) : (
        <p className="text-ink-muted">
          The copies differ only in details Pipeline keeps for itself.
        </p>
      )}
    </Fold>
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
          `The imported copy of “${c.title || KIND_LABELS[c.objectKind] || "this item"}” is older than the version you last received from this sender. Using it replaces your copy and undoes the sender’s later changes. Your current version stays in the item’s history.`,
          { title: "Use the older copy?", confirmLabel: "Use theirs" },
        ))
      )
        return;
      await releaseClient.resolveExchangeConflict(workspaceId, c.id, take);
      if (take) appEvents.emit("project-notes-changed", { workspaceId });
      await onChanged();
    });

  return (
    <div className="mt-4 text-ui-meta">
      {open.length > 0 && (
        <SectionHeading level={4} look="label" className="mb-2">
          Import conflicts awaiting review
        </SectionHeading>
      )}
      {open.map((c) => {
        const cannotTake = c.canTake === false;
        const reason = `conflict-${c.id}-reason`;
        return (
          <div
            key={c.id}
            className="flex flex-wrap items-center gap-2 border-t border-line pt-2"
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
              Keep mine
            </Button>
            <Button
              size="sm"
              disabled={busy || cannotTake}
              aria-describedby={cannotTake ? reason : undefined}
              onClick={() => resolve(c, true)}
            >
              Use theirs
            </Button>
            <Comparison conflict={c} />
          </div>
        );
      })}
      {settled.length > 0 && (
        <Fold
          title="Earlier import decisions"
          detail={settled.length.toLocaleString()}
        >
          <ul className="space-y-1">
            {settled.map((c) => (
              <li key={c.id} className="break-words">
                {heading(c)} · {SETTLED_LABELS[c.state] ?? "Settled"}
              </li>
            ))}
          </ul>
        </Fold>
      )}
    </div>
  );
}
