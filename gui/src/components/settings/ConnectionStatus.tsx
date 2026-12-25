import { useContext, useEffect, useRef, useState } from "react";
import { appClient } from "../../lib/appClient";
import type { DepsReport, Settings } from "../../lib/settingsTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";
import { ReviewSaveState } from "./SaveState";
import ReportIssueLink from "../ReportIssueLink";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { ConnectionState } from "../../lib/connectionStatus";
import { claudePlanConfirmed } from "../../lib/claudePlanNotice";
import ConnectionPill from "./ConnectionPill";
import Button from "../../ui/Button";
import Tooltip from "../../ui/Tooltip";
import Notice from "../../ui/Notice";
import ClaudeSignInWarning from "../ClaudeSignInWarning";

/** A provider card's status pill and connection check. */
export default function ConnectionStatus({
  provider,
  settings,
  catalog,
  loading,
  blocked,
  onCheck,
  dependencies,
}: {
  provider: string;
  settings: Settings;
  catalog?: ModelCatalog;
  loading?: boolean;
  blocked?: boolean;
  onCheck: () => Promise<void>;
  dependencies?: DepsReport | null;
}) {
  const [checking, setChecking] = useState(false);
  const [attempted, setAttempted] = useState(false);
  const [error, setError] = useState("");
  const [checked, setChecked] = useState(false);
  const checkGeneration = useRef(0);
  const saved = useContext(ReviewSaveState);
  const subscription =
    provider === "claude"
      ? settings.claude_access_mode !== "api"
      : provider === "codex" && settings.codex_access_mode !== "api";
  const dependency = dependencies?.deps.find(
    (dep) => dep.name === (provider === "claude" ? "Claude CLI" : "Codex CLI"),
  );
  const key =
    provider === "claude"
      ? settings.anthropic_api_key
      : provider === "codex"
        ? settings.openai_api_key
        : provider === "antigravity"
          ? settings.google_api_key
          : settings.local_api_key;
  useEffect(() => {
    checkGeneration.current += 1;
    setChecking(false);
    setChecked(false);
    setError("");
    setAttempted(false);
    return () => {
      checkGeneration.current += 1;
    };
  }, [key, subscription, settings.claude_access_mode, settings.local_base_url]);
  // A signed-in Claude plan is connected only once its notice is confirmed.
  // Console billing through Claude Code needs none.
  const signedIn: ConnectionState =
    provider === "claude" &&
    settings.claude_access_mode === "subscription" &&
    !claudePlanConfirmed(settings)
      ? "confirmation-needed"
      : "connected";
  const state: ConnectionState = error
    ? "problem"
    : checked
      ? signedIn
      : subscription
        ? dependency?.cli_auth_status === "signed_in"
          ? signedIn
          : dependency?.cli_auth_status === "signed_out"
            ? "sign-in-needed"
            : "not-checked"
        : provider !== "local" && !key
          ? "api-key-needed"
          : loading
            ? "checking"
            : blocked
              ? "saving"
              : catalog?.warning || catalog?.stale
                ? "problem"
                : catalog?.models.length
                  ? "connected"
                  : "not-checked";
  const check = (
    <Button
      disabled={checking || loading || saved.pending || Boolean(saved.error)}
      onClick={async () => {
        const generation = ++checkGeneration.current;
        setChecking(true);
        setAttempted(true);
        setError("");
        setChecked(false);
        try {
          if (subscription) {
            const { readiness: report } = await appClient.executionPlan({
              variables: null,
              extraInputs: null,
              expectedProfileConfigSnapshotId: null,
              diff: false,
              paperPath: null,
              inputInterpretation: null,
            });
            if (generation !== checkGeneration.current) return;
            const dep = report.deps.find(
              (item) =>
                item.name ===
                (provider === "claude" ? "Claude CLI" : "Codex CLI"),
            );
            if (!dep?.found)
              throw new Error(
                dep?.hint || "The provider command is not installed.",
              );
            if (dep.cli_auth_status !== "signed_in")
              throw new Error(
                dep.hint ||
                  "Couldn’t confirm sign-in. Sign in with the provider’s command-line tool.",
              );
            setChecked(true);
          }
          await onCheck();
        } catch (cause) {
          if (generation === checkGeneration.current)
            setError(workbenchErrorMessage(cause));
        } finally {
          if (generation === checkGeneration.current) setChecking(false);
        }
      }}
    >
      {checking ? "Checking…" : "Check connection"}
    </Button>
  );
  return (
    <div className="settings-connection-status">
      <ConnectionPill state={state} live />
      {subscription ? (
        check
      ) : (
        <Tooltip label="This check is free.">{check}</Tooltip>
      )}
      {provider === "claude" && subscription && !error && (
        <ClaudeSignInWarning dependencies={dependencies} className="mt-2" />
      )}
      {(error ||
        (!subscription &&
          catalog?.warning &&
          !blocked &&
          (attempted ||
            Boolean(key) ||
            (provider === "local" && Boolean(settings.local_model))))) && (
        <Notice tone="error" role="alert" className="mt-2">
          <p>{error || catalog?.warning}</p>
          <ReportIssueLink />
        </Notice>
      )}
    </div>
  );
}
