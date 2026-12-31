// The one action list for a finding. A report's finding cards and a
// collection's findings ledger show these items, in this order, on
// right-click. Each place passes the actions it can carry out, and the rest
// stay hidden. Every item but Copy mirrors a control on the card itself.
import { copyText } from "../lib/clipboard";
import { MenuGroups, MenuItem, MenuLabel } from "../ui";

export interface FindingDecision {
  label: string;
  /** Present for a one-of-many choice, such as Undecided or Addressed. */
  checked?: boolean;
  run: () => void;
}

export interface FindingMenuActions {
  /** Open the report the finding came from; the description says which. */
  openReport?: { description?: string; run: () => void };
  /** Open the first page or file it cites; the description says which. */
  viewEvidence?: { description: string; run: () => void };
  decisions?: FindingDecision[];
  /** A heading for the decisions, such as "Decision". */
  decisionsLabel?: string;
  /** Why the decisions are unavailable right now. */
  decisionsBlocked?: string;
  /** Open the card's note field. */
  note?: { run: () => void; hasNote: boolean };
  /** The finding as Markdown: title, severity, text and evidence. */
  markdown?: string;
  /** How many findings `markdown` holds, when more than one. */
  count?: number;
  /** Evidence quotes with their citations. */
  quotes?: string[];
  /** Open the card's choice of a finding to combine this one into. */
  combine?: () => void;
}

export default function FindingMenuItems({
  actions,
}: {
  actions: FindingMenuActions;
}) {
  const {
    openReport,
    viewEvidence,
    decisions = [],
    decisionsBlocked,
    note,
    markdown,
    count = 1,
    quotes = [],
    combine,
  } = actions;
  return (
    <MenuGroups
      groups={[
        [
          openReport && (
            <MenuItem
              key="open"
              onSelect={openReport.run}
              description={openReport.description}
            >
              Open report
            </MenuItem>
          ),
          viewEvidence && (
            <MenuItem
              key="evidence"
              onSelect={viewEvidence.run}
              description={viewEvidence.description}
            >
              Show in document
            </MenuItem>
          ),
        ],
        [
          decisions.length > 0 && actions.decisionsLabel ? (
            <MenuLabel key="label">{actions.decisionsLabel}</MenuLabel>
          ) : null,
          ...decisions.map((decision) => (
            <MenuItem
              key={decision.label}
              checked={decision.checked}
              disabled={Boolean(decisionsBlocked)}
              description={decisionsBlocked}
              onSelect={decision.run}
            >
              {decision.label}
            </MenuItem>
          )),
        ],
        [
          note && (
            <MenuItem key="note" onSelect={note.run}>
              {note.hasNote ? "Edit note" : "Add a note"}
            </MenuItem>
          ),
        ],
        [
          markdown ? (
            <MenuItem
              key="copy"
              onSelect={() =>
                void copyText(
                  markdown,
                  count > 1 ? `${count} findings` : "finding",
                )
              }
            >
              {count > 1 ? `Copy ${count} findings` : "Copy finding"}
            </MenuItem>
          ) : null,
          quotes.length > 0 && (
            <MenuItem
              key="quotes"
              onSelect={() =>
                void copyText(
                  quotes.join("\n"),
                  quotes.length > 1 ? "evidence quotes" : "evidence quote",
                )
              }
            >
              {quotes.length > 1
                ? "Copy evidence quotes"
                : "Copy evidence quote"}
            </MenuItem>
          ),
        ],
        [
          combine && (
            <MenuItem key="combine" onSelect={combine}>
              Combine duplicate into…
            </MenuItem>
          ),
        ],
      ]}
    />
  );
}
