// Sample-only Review history, saved differences, workflow changes and batch.
import {
  finishedReviewCommands,
  finishedReport,
  reviewRuns,
} from "./finishedReview";
import type { InputSlot } from "../../src/lib/workflowTypes";

export function reviewFixture(
  params: URLSearchParams,
  config: object,
  profiles: {
    id: string;
    name: string;
    step_count: number;
    builtin: boolean;
  }[],
  plan: object,
) {
  const [recent, previous] = reviewRuns;
  const [first, second] = finishedReport.step_outputs;
  const old = {
    ...finishedReport,
    step_outputs: [
      {
        ...first,
        raw_text:
          "Table 2 and Table 4 use different samples. Explain which pairs drop out.",
      },
      {
        ...second,
        raw_text: "The event study needs a joint test of the leads.",
      },
      ...finishedReport.step_outputs.slice(2),
    ],
  };
  const one = finishedReviewCommands.get_run_manifest({ runId: recent.run_id });
  const created = Date.now() - 900000;
  const batch = [
    "original/tables/main.pdf",
    "revision/tables/main.pdf",
    "appendix.pdf",
    "slides.pdf",
  ].map((path, i) => ({
    batchId: "county-pairs",
    key: "review-" + i,
    kind: "review",
    label: path.split("/").at(-1),
    inputPath: "/Papers/minwage/" + path,
    profileName: "Paper Review",
    status: i === 3 ? "running" : i === 2 ? "failed" : "done",
    stage: null,
    stageLabel: null,
    waiting: null,
    queuedAt: created,
    startedAt: created,
    finishedAt: i === 3 ? null : created + 400000 + i * 27000,
    runId: reviewRuns[i]?.run_id ?? null,
    error: i === 2 ? "Could not extract text from the appendix." : null,
    partial: i === 1,
    resultAvailable: false,
  }));
  let active = profiles[0].id;
  const slots: InputSlot[] = [
    { key: "report", label: "Prior report", required: true, mode: "document" },
    {
      key: "response",
      label: "Response letter",
      required: true,
      mode: "document",
    },
    {
      key: "appendix",
      label: "Online appendix",
      required: false,
      mode: "document",
    },
  ];
  const current = () => ({
    ...config,
    variables: [],
    extraction: {
      method: "auto",
      input_mode: active === "replication_audit" ? "folder" : "document",
      extra_inputs: active === "referee_response" ? slots : [],
    },
  });
  const setup = () => ({
    ...plan,
    variables: [],
    profileId: active,
    profileConfigSnapshotId: active,
    inputMode: current().extraction.input_mode,
    inputSlots: current().extraction.extra_inputs,
  });
  return {
    get_run_setup: setup,
    get_execution_plan: setup,
    get_pipeline_config: current,
    get_active_profile: () => active,
    switch_profile: ({ id }: { id: string }) => {
      active = id;
      return current();
    },
    create_profile: ({ name }: { name: string }) => ({
      id: "copy-" + name,
      name,
      builtin: false,
      step_count: 2,
    }),
    get_orientation_defaults: { schema: { type: "object" } },
    list_runs:
      params.get("reviews") === "empty"
        ? []
        : [
            ...reviewRuns,
            {
              ...recent,
              run_id: "short",
              profile_name: "Referee response letter",
              profile_id: "referee_response",
              title: recent.title,
              created: "2026-09-26T14:40:00Z",
            },
          ],
    runs_disk_usage: { count: 4, bytes: 11300000 },
    ...(params.get("page") === "batch"
      ? { list_run_queue: { limit: 2, runs: batch } }
      : {}),
    get_run_report: ({ runId }: { runId: string }) =>
      runId === previous.run_id
        ? old
        : finishedReviewCommands.get_run_report({ runId }),
    get_run_manifest: ({ runId }: { runId: string }) =>
      runId === previous.run_id
        ? { ...one, ...previous }
        : finishedReviewCommands.get_run_manifest({ runId }),
  };
}
