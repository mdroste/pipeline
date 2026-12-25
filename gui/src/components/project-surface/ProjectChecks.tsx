import { useState } from "react";
import { deskClient, type DeskRecord } from "../../lib/deskClient";
import { studioClient } from "../../lib/studioClient";
import {
  projectIntegrations,
  type CheckPolicy,
} from "../../lib/projectIntegrations";
import { Inspect } from "../research-studio/shared";
import { useStudioAction } from "../research-studio/useStudioAction";
import { plainLabel } from "../research-panel/format";
import { dateTimeLabel } from "../../lib/time";
import { Button, Checkbox, TextField } from "../../ui";
import { Icon } from "../../ui/icons";
import ActionError from "./ActionError";
import "./map/ChecksPage.css";

/**
 * The citation-key check a researcher sets up, with its past results. Its
 * settings and results are read when asked for, so nothing here says whether
 * the check holds until then.
 */
export default function ProjectChecks({
  workspaceId,
  layout = "section",
}: {
  workspaceId: string;
  /** "row" on the Checks page, in the style of the checks above it. */
  layout?: "section" | "row";
}) {
  const [policy, setPolicy] = useState<CheckPolicy>({
    enabled: false,
    sourcePath: "main.tex",
    bibliographies: ["references.bib"],
  });
  const [revision, setRevision] = useState<number | null>(null);
  const [history, setHistory] = useState<DeskRecord[]>([]);
  const [notice, setNotice] = useState("");
  const action = useStudioAction();
  const { busy, error } = action;
  // What the last action was, so a failure can say what didn't happen.
  const [failed, setFailed] = useState("Couldn't finish this.");
  const run = (lead: string, work: () => Promise<unknown>) => {
    setFailed(lead);
    return action.run(work);
  };
  const load = async () => {
    const [policies, receipts] = await Promise.all([
      studioClient.records(workspaceId, "check_policy"),
      deskClient.records(workspaceId, "check_receipt"),
    ]);
    if (policies[0]) setPolicy(policies[0].body);
    setRevision(policies[0]?.revision ?? 0);
    setHistory(receipts);
  };
  const configure = () => void run("Couldn't load the check settings.", load);
  const details = (
    <>
      <ActionError lead={failed} error={error} />
      {revision !== null && (
        <>
          <TextField
            label="Checked TeX source"
            value={policy.sourcePath}
            onChange={(event) =>
              setPolicy({ ...policy, sourcePath: event.target.value })
            }
          />
          <TextField
            multiline
            label="Bibliographies (one project path per line)"
            value={policy.bibliographies.join("\n")}
            onChange={(event) =>
              setPolicy({
                ...policy,
                bibliographies: event.target.value.split("\n"),
              })
            }
          />
          <Checkbox
            label="Check after saving one of these files in Pipeline"
            checked={policy.enabled}
            onChange={(enabled) => setPolicy({ ...policy, enabled })}
          />
          <p className="text-xs">
            Checks for missing and duplicate citation keys on this computer. No
            model or network access needed.
          </p>
          <Button
            disabled={busy}
            onClick={() =>
              void run("Couldn't save the check settings.", async () => {
                const saved = await projectIntegrations.saveCheckPolicy(
                  workspaceId,
                  revision,
                  {
                    ...policy,
                    bibliographies: policy.bibliographies
                      .map((path) => path.trim())
                      .filter(Boolean),
                  },
                );
                setPolicy(saved.body);
                setRevision(saved.revision);
                setNotice("Settings saved.");
              })
            }
          >
            Save check settings
          </Button>{" "}
          <Button
            disabled={busy || revision === 0}
            onClick={() =>
              void run("Couldn't check the saved files.", async () => {
                await projectIntegrations.runCheck(workspaceId);
                await load();
                setNotice("Checked saved files.");
              })
            }
          >
            Check saved files now
          </Button>
        </>
      )}
      {history.map((receipt) => (
        <details key={receipt.id}>
          <summary>
            {plainLabel(String(receipt.body.outcome))} ·{" "}
            {dateTimeLabel(receipt.createdAt)}
          </summary>
          <Inspect value={receipt.body} label="Input versions and result" />
        </details>
      ))}
      {notice && <p role="status">{notice}</p>}
    </>
  );
  if (layout === "row")
    return (
      <section className="checks-section" aria-label="Research checks">
        <div className="checks-head">
          <h2>Research checks</h2>
        </div>
        <ul className="checks-rows">
          <li>
            <div className="checks-row checks-fact">
              <Icon name="book" />
              <span className="checks-title">Citation keys</span>
              <span className="checks-detail">
                Checks the citation keys in your paper against your
                bibliographies.
              </span>
              <button
                type="button"
                className="checks-action"
                disabled={busy}
                onClick={configure}
              >
                Configure and view history
              </button>
            </div>
            <div className="checks-setup space-y-3">{details}</div>
          </li>
        </ul>
      </section>
    );
  return (
    <section className="project-section space-y-3">
      <h3>Research checks</h3>
      <p className="text-xs text-ink-muted">
        Check citation keys in your paper and bibliographies.
      </p>
      <Button disabled={busy} onClick={configure}>
        Configure and view history
      </Button>
      {details}
    </section>
  );
}
