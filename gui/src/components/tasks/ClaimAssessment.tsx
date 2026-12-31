/** What an assessor found, claim by claim, in an investigation's round or a
 * discovery's paper. The IDs, the assessor and the version it read belong in
 * the pane's Technical details: `claimRows` gives them as its rows. */
import type { ClaimRecord } from "../../lib/claimRecord";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";

const VERDICTS: Record<string, string> = {
  supported: "Supported",
  refuted: "Refuted",
  unresolved: "Unresolved",
  infeasible: "Couldn’t be tested",
};
const KINDS: Record<string, string> = {
  theory: "Theory",
  empirical: "Empirical",
  interpretation: "Interpretation",
};
const ROLES: Record<string, string> = {
  assumptions: "Assumptions",
  derivation: "Derivation or counterexample",
  data: "Data version",
  procedure: "Code or approved plan",
  output: "Checked output",
  table: "Table or reported result",
  passage: "Passage",
  review: "Referee assessment",
};
const ORIGINS: Record<string, string> = {
  investigatorMemo: "investigator’s memo",
  manuscript: "manuscript",
  suppliedInput: "original input file",
  projectAccount: "project account",
  refereeAssessment: "referee assessment",
  capturedFile: "captured file",
  sourceRevision: "source version",
  checkedExecution: "completed command",
  failedExecution: "unsuccessful command",
  importedExecution: "command run on another computer",
  other: "unclassified record",
};

/** "Evidence 1" and so on for each record an assessment cites, in order. */
export function numberEvidence(record: ClaimRecord) {
  const names = new Map<string, string>();
  for (const { evidenceId } of record.claims.flatMap((c) => c.evidence))
    if (!names.has(evidenceId))
      names.set(evidenceId, `Evidence ${names.size + 1}`);
  return names;
}

/** Who assessed what, and the ID behind each "Evidence 1", as rows for
 * Technical details. `of` names the round or the paper, such as "Round 2", and
 * `evidenceName` is the pane's own name for a record, as below. */
export function claimRows(
  record: ClaimRecord | null | undefined,
  of: string,
  evidenceName?: (id: string) => string,
): [label: string, value: string][] {
  if (!record) return [];
  // A later format may keep its evidence elsewhere.
  const evidence =
    record.schemaVersion === 1 ? [...numberEvidence(record)] : [];
  return [
    [`${of} assessor`, `${record.assessorRole} (${record.assessorChild})`],
    [`${of} version assessed`, record.subjectVersion],
    ...evidence.map(([id, number]): [string, string] => [
      `${of}, ${evidenceName?.(id) ?? number}`,
      id,
    ]),
  ];
}

export default function ClaimAssessment({
  record,
  earlier,
  onAccept,
  busy,
  evidenceName,
  onEvidence,
}: {
  record?: ClaimRecord | null;
  earlier: boolean;
  onAccept?: () => void;
  busy: boolean;
  /** The pane's own name for a record. Left out, they are numbered here. */
  evidenceName?: (id: string) => string;
  /** Opens a record, where the pane can show one. */
  onEvidence?: (id: string, opener: HTMLElement) => void;
}) {
  if (!record)
    return earlier ? (
      <p>No claim details were saved for this assessment.</p>
    ) : null;
  if (record.schemaVersion !== 1)
    return <p>Update Pipeline to read this assessment.</p>;
  const numbers = numberEvidence(record);
  const name = (id: string) => evidenceName?.(id) ?? numbers.get(id);
  return (
    <section aria-label="Claim assessment">
      <p>
        <strong>
          {record.supported ? "Evidence complete" : "Evidence incomplete"}
        </strong>
        {record.acceptedAt != null && " · Accepted"}
      </p>
      <Fold title="Claims and inspected evidence">
        {record.claims.length > 0 && (
          <ul className="divide-y divide-line">
            {record.claims.map((c, i) => (
              <li key={i} className="py-2">
                <strong>{c.claim}</strong>
                <p className="ui-muted">
                  {[
                    VERDICTS[c.verdict] ?? "Unresolved",
                    c.kind && KINDS[c.kind],
                    c.target !== c.claim && c.target,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
                <p>Scope: {c.scope}</p>
                {c.evidence.map((e, j) => (
                  <p key={j}>
                    {ROLES[e.role] ?? "Record"}:{" "}
                    {onEvidence ? (
                      <Button
                        size="sm"
                        variant="link"
                        onClick={(event) =>
                          onEvidence(e.evidenceId, event.currentTarget)
                        }
                      >
                        {name(e.evidenceId)}
                      </Button>
                    ) : (
                      name(e.evidenceId)
                    )}{" "}
                    ({ORIGINS[e.origin] ?? ORIGINS.other}), {e.location}.{" "}
                    {e.observed}
                  </p>
                ))}
                {c.comparison && (
                  <p>
                    Reported {c.comparison.reported}. Reproduced{" "}
                    {c.comparison.reproduced} ({c.comparison.decimalPlaces}{" "}
                    decimal places).
                  </p>
                )}
                {c.objections.map((s, j) => (
                  <p key={j}>Unresolved: {s}</p>
                ))}
              </li>
            ))}
          </ul>
        )}
        {record.objections.map((s, i) => (
          <p key={i}>Unresolved: {s}</p>
        ))}
      </Fold>
      {record.supported && record.acceptedAt == null && onAccept && (
        <Button size="sm" disabled={busy} onClick={onAccept}>
          Accept this assessment
        </Button>
      )}
    </section>
  );
}
