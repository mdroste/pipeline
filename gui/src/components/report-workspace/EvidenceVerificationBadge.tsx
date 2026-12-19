// What Pipeline's own check of a quoted passage found, as plain colored text.
// The explanation is a tooltip on a focusable label, so keyboard and pointer
// readers both reach it; screen readers hear it with the label.
import type { EvidenceVerificationStatus } from "../../lib/issues";
import Tooltip from "../../ui/Tooltip";
import { QUOTE_CHECK_LABELS, quoteCheck } from "./quoteStatus";

const DETAILS: Record<EvidenceVerificationStatus, string> = {
  verified: "Pipeline found this text where it is cited.",
  verified_with_normalization:
    "Pipeline found this text where it is cited, allowing for formatting differences or an ellipsis.",
  partially_verified:
    "The text appears elsewhere in the document, its location does not exist, or only a close paraphrase was found.",
  not_found:
    "Pipeline could not find this text in the extracted document. Check the source before relying on this finding.",
  not_checkable:
    "There is no quote to check, it cites an outside source, or the cited file was not saved with the review.",
};

const TONES = {
  found: "text-success",
  partial: "text-warning",
  not_found: "text-danger",
} as const;

/** The result's label and its explanation, for a finding's evidence. */
export function verificationText(status: EvidenceVerificationStatus): {
  label: string;
  detail: string;
} {
  const check = quoteCheck(status);
  return {
    label: check ? QUOTE_CHECK_LABELS[check] : "Not checkable",
    detail: `${DETAILS[status]} This checks the quote, not whether the finding is correct.`,
  };
}

export function EvidenceVerificationBadge({
  status,
}: {
  status?: EvidenceVerificationStatus;
}) {
  if (!status) return null;
  const { label, detail } = verificationText(status);
  const check = quoteCheck(status);
  return (
    <Tooltip label={detail}>
      <span
        tabIndex={0}
        aria-label={`${label}. ${detail}`}
        className={`rounded-sm text-ui-meta font-medium ${check ? TONES[check] : "text-ink-muted"}`}
      >
        {label}
      </span>
    </Tooltip>
  );
}
