import { useEffect, useState } from "react";
import { appClient } from "../../lib/appClient";
import { artifactClient } from "../../lib/artifactClient";
import { router } from "../../lib/router";
import { dateTimeLabel } from "../../lib/time";
import type { LeftReview } from "../../lib/reviewTypes";
import Banner from "../../ui/Banner";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import { notify } from "../DialogService";
import { BANNER_PRIORITY, useBannerTurn } from "./bannerSlot";

/** Documents New review can take together: one workflow, one project link. */
function together(reviews: LeftReview[]): LeftReview[][] {
  const groups = new Map<string, LeftReview[]>();
  for (const review of reviews) {
    if (
      review.runId ||
      review.inputMissing ||
      !review.inputPath ||
      review.inputInterpretation !== "document"
    )
      continue;
    const key = JSON.stringify([review.profileId, review.reviewHandoffId]);
    groups.set(key, [...(groups.get(key) ?? []), review]);
  }
  return [...groups.values()].filter((group) => group.length > 1);
}

/** Whether Pipeline closed while the review was reading its document. */
function wasReading(review: LeftReview): boolean {
  return !!review.started && !!review.inputPath && !review.runId;
}

/** The notice's sentence, without its end, and the title of its list. */
function describe(reviews: LeftReview[]): {
  message: string;
  ending: string;
  title: string;
} {
  const one = reviews.length === 1;
  const count = one ? "1 review" : `${reviews.length} reviews`;
  const reading = reviews.filter(wasReading).length;
  if (reading === 0)
    return {
      message: `${count} ${one ? "was" : "were"} waiting when Pipeline closed`,
      ending: " and didn’t start.",
      title: "Reviews that didn’t start",
    };
  if (reading === reviews.length)
    return {
      message: `${count} ${one ? "was still reading its document" : "were still reading their documents"} when Pipeline closed`,
      ending: ".",
      title: "Reviews that stopped while reading",
    };
  return {
    message: `${count} were waiting or still reading when Pipeline closed`,
    ending: ".",
    title: "Reviews that didn’t start or finish reading",
  };
}

/**
 * Names the reviews that were waiting, or still reading their document, when
 * Pipeline last closed. Review history has neither. Each one can
 * be set up again in New review, or for a re-run, opened in Review history,
 * and then leaves the list. Nothing starts from here.
 */
export default function LeftReviewsNotice({
  onSetUp,
  onOpenRun,
}: {
  /** Opens New review with the documents and their workflow. False if it
   *  couldn't, which it explains. */
  onSetUp: (reviews: LeftReview[]) => Promise<boolean>;
  onOpenRun: (runId: string) => Promise<void>;
}) {
  const [reviews, setReviews] = useState<LeftReview[]>([]);
  const [listed, setListed] = useState(false);
  useEffect(() => {
    let live = true;
    appClient
      .leftReviews()
      .then((left) => live && setReviews(left))
      .catch((error) =>
        console.warn("Unable to read the reviews left waiting:", error),
      );
    return () => {
      live = false;
    };
  }, []);
  const { message, ending, title } = describe(reviews);
  const shown = useBannerTurn(
    "left-reviews",
    reviews.length > 0
      ? { priority: BANNER_PRIORITY.reviewsLeft, label: message }
      : null,
  );
  if (reviews.length === 0) return null;
  const forget = (keys: string[]) => {
    setReviews((old) => old.filter((review) => !keys.includes(review.key)));
    void appClient
      .dismissLeftReviews(keys)
      .catch((error) =>
        console.warn("Unable to dismiss the reviews left waiting:", error),
      );
  };
  const setUp = async (chosen: LeftReview[]) => {
    setListed(false);
    if (await onSetUp(chosen)) forget(chosen.map((review) => review.key));
  };
  const openOriginal = async (review: LeftReview, runId: string) => {
    setListed(false);
    const found = await artifactClient.manifest(runId).then(
      () => true,
      () => false,
    );
    if (!found) {
      notify(
        `Couldn’t open ${review.title}. The original review is in Trash or was deleted.`,
        "error",
      );
      return;
    }
    await onOpenRun(runId);
    if (router.route.page === "history") forget([review.key]);
  };
  const groups = together(reviews);
  const mixed = reviews.some(wasReading) && !reviews.every(wasReading);
  return (
    <>
      {shown && (
        <Banner
          onDismiss={() => forget(reviews.map((review) => review.key))}
          actions={
            <Button size="sm" onClick={() => setListed(true)}>
              {reviews.length === 1 ? "Show review" : "Show reviews"}
            </Button>
          }
        >
          {message}
          {ending}
        </Banner>
      )}
      <Dialog
        open={listed}
        onClose={() => setListed(false)}
        inertBackground
        title={title}
        closeButton
        footer={
          groups.length > 0
            ? groups.map((group) => (
                <Button
                  key={group[0].key}
                  size="sm"
                  onClick={() => void setUp(group)}
                >
                  {`Set up all ${group.length} for ${group[0].profileName}`}
                </Button>
              ))
            : undefined
        }
      >
        <ul className="divide-y divide-line">
          {reviews.map((review) => (
            <li
              key={review.key}
              className="flex items-center justify-between gap-3 py-2"
            >
              <span id={`left-${review.key}`} className="min-w-0">
                <span
                  className="block truncate"
                  title={review.inputPath || review.title}
                >
                  {review.title}
                </span>
                <span className="block text-ui-meta text-ink-muted">
                  {[
                    review.profileName,
                    dateTimeLabel(review.queuedAt),
                    mixed && wasReading(review) && "Stopped while reading",
                    review.inputMissing && "Document not found",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
              {(review.runId || !review.inputMissing) && (
                <Button
                  size="sm"
                  className="shrink-0"
                  aria-describedby={`left-${review.key}`}
                  onClick={() =>
                    void (review.runId
                      ? openOriginal(review, review.runId)
                      : setUp([review]))
                  }
                >
                  {review.runId ? "Open in Review history" : "Set up again"}
                </Button>
              )}
            </li>
          ))}
        </ul>
      </Dialog>
    </>
  );
}
