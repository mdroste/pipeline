import { invoke } from "@tauri-apps/api/core";
import type { StepConfig } from "./workflowTypes";

/** A host check a workflow step can run (mirrors the Rust registry). */
export interface AnalyzerInfo {
  id: string;
  version: number;
  label: string;
  description: string;
  reads: string[];
  networkServices: string[];
  networkPayload: string;
  bookkeeping?: boolean;
}

/** The registry's bookkeeping checks: they only prepare or tidy what the steps
 *  around them use. The designer shows them; lists of what a review does don't. */
const BOOKKEEPING: ReadonlySet<string> = new Set([
  "prose_find",
  "prose_verdicts",
  "prose_marks",
  "prose_versions",
  "prose_report",
]);

export const isBookkeeping = (step: StepConfig) =>
  !!step.analyzer && BOOKKEEPING.has(step.analyzer.id);

/** A Pangram Check has to be the only step of its workflow, so the designer
 *  shows it but doesn't offer it as a step to add. */
export const standsAlone = (id?: string) => id === "pangram_check";

/** What one analyzer step reads and sends, from the run preview. */
export interface HostCheck {
  stepId: string;
  stepLabel: string;
  analyzer: string;
  reads: string[];
  networkServices: string[];
  networkPayload: string;
}

let cached: Promise<AnalyzerInfo[]> | null = null;

export function listAnalyzers(): Promise<AnalyzerInfo[]> {
  cached ??= invoke<AnalyzerInfo[]>("list_analyzers").catch((error) => {
    cached = null;
    throw error;
  });
  return cached;
}

export function analyzerNetworkEnabled(step: StepConfig): boolean {
  return step.analyzer?.options?.network === true;
}

/** A new enabled analyzer step; it has no prompt, providers, or model. */
export function analyzerStep(
  info: AnalyzerInfo,
  id: string,
  network: boolean,
): StepConfig {
  return {
    id,
    label: info.label,
    kind: "analyzer",
    analyzer: {
      id: info.id,
      version: info.version,
      ...(info.networkServices.length > 0 ? { options: { network } } : {}),
    },
    prompt: "",
    enabled: true,
    phase: "parallel",
    tools: [],
    agents: [],
    after: [],
    context: { include: [] },
  };
}
