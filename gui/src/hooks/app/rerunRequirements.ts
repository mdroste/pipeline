import { confirmDialog, promptDialog } from "../../components/DialogService";
import { appClient } from "../../lib/appClient";

/**
 * Settle what a past run needs before it is queued: the researcher's agreement
 * to anything they must know, and its secret variables, whose values a run
 * never keeps. Resolves to the secrets, or null when the researcher cancels.
 */
export async function confirmRerunRequirements(
  runId: string,
  onlyFailed: boolean,
): Promise<{
  variables: Record<string, string>;
  expectedFingerprint: string;
} | null> {
  const {
    fingerprint,
    secrets,
    notice,
    repeats,
    agent_notice: agentNotice,
  } = await appClient.rerunRequirements(runId, onlyFailed);
  if (
    notice &&
    !(await confirmDialog(notice, {
      title: "Use the current workflow?",
      confirmLabel: "Use current workflow",
    }))
  ) {
    return null;
  }
  if (
    repeats &&
    !(await confirmDialog(repeats, {
      title: "Run finished steps again?",
      confirmLabel: "Resume review",
    }))
  ) {
    return null;
  }
  if (
    agentNotice &&
    !(await confirmDialog(agentNotice, {
      title: "Use the same models as before?",
      confirmLabel: "Use same models",
    }))
  ) {
    return null;
  }
  const variables: Record<string, string> = {};
  for (const secret of secrets) {
    const value = await promptDialog(
      `${secret.label} is not saved with the run. Enter it again to continue.`,
      {
        title: "Enter a secret value",
        label: secret.label,
        confirmLabel: "Continue",
        concealed: true,
      },
    );
    if (value === null) return null;
    variables[secret.key] = value;
  }
  return { variables, expectedFingerprint: fingerprint };
}
