import { useEffect, useState } from "react";
import {
  discoveryClient,
  type DiscoveryDefinition,
  type DiscoveryBudgetPreview,
} from "../../lib/discoveryClient";
import { ReviewEstimate } from "../tasks/Budget";
import { workbenchErrorMessage } from "../../lib/workbenchError";
export default function BudgetPreview({
  definition: d,
}: {
  definition: DiscoveryDefinition;
}) {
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
  return (
    <section aria-label="Budget preview">
      <h4>Budget preview</h4>
      {preview ? (
        <>
          <p>
            The shortlist and {d.paperCount} ranked paper
            {d.paperCount !== 1 ? "s" : ""} take an estimated{" "}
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
              {preview.screenedAtLimit} of {d.candidateCount} projects.
            </p>
          )}
          {preview.firstAssessment !== null &&
            d.maxActions < preview.firstAssessment && (
              <p>
                The earliest project assessment is action{" "}
                {preview.firstAssessment}.
              </p>
            )}
          {d.reviewProfileId && <p>Each Review counts as one action.</p>}
        </>
      ) : (
        <p>
          {error
            ? "Budget preview unavailable: " + error
            : "Calculating action range…"}
        </p>
      )}
      <ReviewEstimate profile={d.reviewProfileId} />
    </section>
  );
}
