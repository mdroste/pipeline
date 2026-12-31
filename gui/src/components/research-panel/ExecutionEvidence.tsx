import { useState } from "react";
import { projectClient } from "../../lib/projectClient";
import { appEvents } from "../../lib/appEvents";
import { declaredFileHashes } from "../../lib/analysisSetup";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";

export default function ExecutionEvidence({
  workspaceId,
  run,
}: {
  workspaceId: string;
  run: ResearchExecution;
}) {
  const [drift, setDrift] = useState("");
  const [busy, setBusy] = useState(false);
  const artifacts = Array.isArray(run.outputManifest.artifacts)
    ? (run.outputManifest.artifacts as {
        path: string;
        artifactId: string;
        contentHash: string;
      }[])
    : [];
  const check = async () => {
    setBusy(true);
    try {
      if (!run.profileId)
        throw new Error("This run has no local command setup to compare with.");
      const current = await projectClient.previewExecution(run.profileId);
      const changed =
        declaredFileHashes(run.inputManifest) !==
        declaredFileHashes(current.inputs);
      const exact =
        run.validation.authorizationFingerprint === current.fingerprint;
      setDrift(
        exact
          ? "The saved command, listed inputs, and environment still match. Other dependencies were not checked."
          : changed
            ? "Some listed inputs changed or are unavailable. Review the input details before rerunning."
            : "Pipeline couldn’t confirm that this run matches the current command and environment. Review the details before relying on its output.",
      );
    } catch (cause) {
      setDrift(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  };
  return (
    <div className="space-y-2 text-ui-meta">
      <p>
        Covers listed inputs and outputs. Other data, packages, or notebook
        state may be missing.
      </p>
      <Button size="sm" disabled={busy} onClick={() => void check()}>
        {busy ? "Checking inputs…" : "Compare with current inputs"}
      </Button>
      {drift && <p role="status">{drift}</p>}
      {artifacts.length > 0 && (
        <ul>
          {artifacts.map((artifact) => (
            <li key={artifact.artifactId}>
              <Button
                variant="link"
                onClick={() =>
                  appEvents.emit("open-object", {
                    workspaceId,
                    object: {
                      kind: "artifact",
                      id: artifact.artifactId,
                      revision: artifact.contentHash,
                    },
                  })
                }
              >
                {artifact.path} · saved output
              </Button>
            </li>
          ))}
        </ul>
      )}
      <Fold title="Full record" variant="quiet">
        <pre className="max-h-80 overflow-auto whitespace-pre-wrap">
          {JSON.stringify(
            {
              command: run.command,
              cwd: run.cwd,
              inputs: run.inputManifest,
              environment: run.validation.authorizedLaunch,
              runtime: run.validation.runtimeIdentity,
              outputs: run.outputManifest,
              validation: run.validation,
            },
            null,
            2,
          )}
        </pre>
      </Fold>
    </div>
  );
}
