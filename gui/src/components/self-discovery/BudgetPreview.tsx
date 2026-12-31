import { useEffect, useState } from "react";
import {
  discoveryClient,
  type DiscoveryDefinition,
  type DiscoveryBudgetPreview,
} from "../../lib/discoveryClient";
import { ReviewEstimate } from "../tasks/Budget";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Spinner from "../../ui/Spinner";
import { MAXIMUM_ACTIONS } from "../tasks/limits";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { plural } from "../../lib/format";

/** How many actions a discovery needs, read again as its settings change. */
function useBudgetPreview(d: DiscoveryDefinition) {
  const [preview, setPreview] = useState<DiscoveryBudgetPreview | null>(null),
    [error, setError] = useState("");
  // The estimate ignores the brief, ranking priorities and input files, so
  // typing in those boxes must not refetch or blank the preview.
  const budgetKey = JSON.stringify({
    ...d,
    prompt: "",
    rankingPriorities: "",
    inputPaths: [],
  });
  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => {
      void discoveryClient
        .budgetPreview(JSON.parse(budgetKey) as DiscoveryDefinition)
        .then((r) => {
          if (!live) return;
          setPreview(r);
          setError("");
        })
        .catch((e) => {
          if (!live) return;
          setPreview(null);
          setError(workbenchErrorMessage(e));
        });
    }, 300);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [budgetKey]);
  return { preview, error };
}

/** In setup, one line when the action limit is too low for the full run. */
export function ActionLimitWarning({
  definition,
}: {
  definition: DiscoveryDefinition;
}) {
  const { preview } = useBudgetPreview(definition);
  if (!preview || preview.reachable) return null;
  return (
    <Notice tone="warning" variant="inline" role="status">
      Raise {MAXIMUM_ACTIONS} to at least {preview.portfolioMin} for the full
      run.
    </Notice>
  );
}

/** The estimate itself, on the setup check. */
export default function BudgetPreview({
  definition: d,
}: {
  definition: DiscoveryDefinition;
}) {
  const { preview, error } = useBudgetPreview(d);
  return (
    <section aria-label="Budget preview">
      <SectionHeading level={3}>Budget preview</SectionHeading>
      {preview ? (
        <>
          <p>
            The shortlist and {plural(d.paperCount, "ranked paper")} take an
            estimated{" "}
            <strong>
              {preview.portfolioMin}–{preview.conditionalHigh} actions
            </strong>
            . Your limit is {d.maxActions}.
          </p>
          <p>
            The shortlist alone needs at least {preview.shortlistMin} actions.
            Allow extra actions for fixes and retries.
          </p>
          {!preview.reachable && (
            <p>
              Raise the limit to at least {preview.portfolioMin} for the full
              run, or keep this limit for partial results.
            </p>
          )}
          {preview.screenedAtLimit < d.candidateCount && (
            <p>
              At this limit, Pipeline can screen at most{" "}
              {preview.screenedAtLimit} of {d.candidateCount} ideas.
            </p>
          )}
          {preview.firstAssessment !== null &&
            d.maxActions < preview.firstAssessment && (
              <p>
                The first idea is assessed at action {preview.firstAssessment}.
              </p>
            )}
          {d.reviewProfileId && <p>Each Review counts as one action.</p>}
        </>
      ) : error ? (
        <Notice tone="error" variant="inline">
          Budget preview unavailable: {error}
        </Notice>
      ) : (
        <Spinner inline label="Calculating action range…" />
      )}
      <ReviewEstimate profile={d.reviewProfileId} />
    </section>
  );
}
