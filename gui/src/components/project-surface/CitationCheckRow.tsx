import { useEffect, useState } from "react";
import useReopenCount from "../../hooks/useReopenCount";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { projectIntegrations } from "../../lib/projectIntegrations";
import { studioClient, type StudioRecords } from "../../lib/studioClient";
import { dateTimeLabel, relativeTime } from "../../lib/time";
import { Button } from "../../ui";
import { Icon } from "../../ui/icons";
import { useStudioAction } from "../research-studio/useStudioAction";
import ActionError from "./ActionError";
import { checkFindings } from "./citationCheck";
import { requestComposer } from "./composerRequest";
import { CheckMark } from "./map/OverviewChecks";
import "./map/ChecksPage.css";

const LOAD_FAILED = "Couldn’t load the last citation check.";

/**
 * The citation-key check on the Checks page: its latest result, and running it
 * again. The files it reads are chosen in Project settings.
 */
export default function CitationCheckRow({
  workspaceId,
  active = true,
}: {
  workspaceId: string;
  /** False while the page is hidden; showing it again reads the result. */
  active?: boolean;
}) {
  const { navigate } = useProjectEnvironment();
  const [ready, setReady] = useState(false);
  const [result, setResult] = useState<StudioRecords["check_state"] | null>(
    null,
  );
  const [notice, setNotice] = useState("");
  const action = useStudioAction();
  const { busy, error } = action;
  // What the last action was, so a failure can say what didn't happen.
  const [failed, setFailed] = useState("Couldn’t finish this.");
  const run = (lead: string, work: () => Promise<unknown>) => {
    setFailed(lead);
    setNotice("");
    return action.run(work);
  };
  const load = async () => {
    const [policies, states] = await Promise.all([
      studioClient.records(workspaceId, "check_policy"),
      studioClient.records(workspaceId, "check_state"),
    ]);
    setReady(policies.length > 0);
    setResult(states[0]?.body ?? null);
  };
  const reload = () => void run(LOAD_FAILED, load);
  const reopened = useReopenCount(active);
  useEffect(() => {
    if (active) reload();
  }, [workspaceId, reopened]);
  const openSettings = () => {
    requestComposer(workspaceId, "citation-check");
    void navigate({
      page: "workspace",
      projectId: workspaceId,
      destination: "project-settings",
    });
  };
  return (
    <section className="checks-section" aria-label="Research checks">
      <div className="checks-head">
        <h2>Research checks</h2>
      </div>
      <ul className="checks-rows">
        <li
          data-status={
            result && result.outcome !== "passed" ? "attention" : undefined
          }
        >
          <div className="checks-row checks-fact">
            {result ? (
              <CheckMark
                status={result.outcome === "passed" ? "pass" : "attention"}
              />
            ) : (
              <Icon name="book" />
            )}
            <span className="checks-title">Citation keys</span>
            <span className="checks-detail">
              {result ? (
                <>
                  {checkFindings(result, 3).join(" ")}{" "}
                  <span title={dateTimeLabel(result.checkedAt)}>
                    Checked {relativeTime(result.checkedAt)}.
                  </span>
                </>
              ) : ready ? (
                "Not checked yet."
              ) : (
                "Checks the citation keys in your paper against your bibliographies."
              )}
            </span>
            <span className="flex flex-wrap justify-end gap-x-3">
              {ready && (
                <Button
                  size="sm"
                  variant="link"
                  className="-my-1"
                  disabled={busy}
                  onClick={() =>
                    void run("Couldn’t check the saved files.", async () => {
                      await projectIntegrations.runCheck(workspaceId);
                      await load();
                      setNotice("Checked saved files.");
                    })
                  }
                >
                  Check saved files now
                </Button>
              )}
              <Button
                size="sm"
                variant="link"
                className="-my-1"
                onClick={openSettings}
              >
                Check settings
              </Button>
            </span>
          </div>
          <span className="sr-only" role="status">
            {notice}
          </span>
          {error && (
            <div className="checks-setup">
              <ActionError
                lead={failed}
                error={error}
                // Checking again has its own button.
                retry={failed === LOAD_FAILED ? reload : undefined}
              />
            </div>
          )}
        </li>
      </ul>
    </section>
  );
}
