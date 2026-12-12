import type { ExecutionPlanEnvelope } from "./appRunPreparation";
import { workbenchErrorMessage } from "./workbenchError";

export interface BatchDocument {
  path: string;
  plan: ExecutionPlanEnvelope;
}

export class BatchReadinessError extends Error {
  constructor(
    path: string,
    readonly readiness: ExecutionPlanEnvelope["readiness"],
  ) {
    const missing = readiness.deps.filter(
      (dep) =>
        dep.required &&
        (!dep.found ||
          dep.authenticated === false ||
          (dep.cli_auth_status === "unknown" && dep.authenticated !== true)),
    );
    super(
      `${path}: ${missing.map((dep) => [dep.name, dep.hint].filter(Boolean).join(" · ")).join(", ") || "Review setup is incomplete."}`,
    );
  }
}

export async function prepareBatchDocuments(
  paths: string[],
  prepare: (path: string) => Promise<ExecutionPlanEnvelope>,
): Promise<BatchDocument[]> {
  const documents: BatchDocument[] = [];
  for (const path of paths) {
    try {
      const plan = await prepare(path);
      if (!plan.readiness.ready) {
        throw new BatchReadinessError(path, plan.readiness);
      }
      // Each launch fingerprint includes its own paper path. Only the
      // editable profile fingerprint is shared across the batch.
      const first = documents[0]?.plan;
      if (
        first &&
        first.profileConfigSnapshotId !== plan.profileConfigSnapshotId
      )
        throw new Error(
          "Review settings changed during preparation. Preview the batch again.",
        );
      documents.push({ path, plan });
    } catch (error) {
      if (error instanceof BatchReadinessError) throw error;
      throw new Error(`${path}: ${workbenchErrorMessage(error)}`);
    }
  }
  return documents;
}
