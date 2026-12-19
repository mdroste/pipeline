import { useState } from "react";
import { deskClient, type DeskRecord } from "../../lib/deskClient";
import { studioClient } from "../../lib/studioClient";
import {
  projectIntegrations,
  type CheckPolicy,
} from "../../lib/projectIntegrations";
import { Inspect, useAction } from "../research-studio/shared";
import { plainLabel } from "../research-panel/format";
import { dateTimeLabel } from "../../lib/time";
import { Button, Checkbox, TextField } from "../../ui";
import ActionError from "./ActionError";

export default function ProjectChecks({
  workspaceId,
}: {
  workspaceId: string;
}) {
  const [policy, setPolicy] = useState<CheckPolicy>({
    enabled: false,
    sourcePath: "main.tex",
    bibliographies: ["references.bib"],
  });
  const [revision, setRevision] = useState<number | null>(null);
  const [history, setHistory] = useState<DeskRecord[]>([]);
  const [notice, setNotice] = useState("");
  const action = useAction();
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
  return (
    <section className="project-section space-y-3">
      <h3>Research checks</h3>
      <p className="text-xs text-ink-muted">
        Check citation keys in your TeX files and bibliographies.
      </p>
      <Button
        disabled={busy}
        onClick={() => void run("Couldn't load the check settings.", load)}
      >
        Configure checks and view history
      </Button>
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
    </section>
  );
}
