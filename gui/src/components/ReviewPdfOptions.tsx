import { useState } from "react";
import { PDF_METHODS, REVIEW_PDF_METHODS } from "../lib/pdfMethods";
import Button from "../ui/Button";
import Fold from "../ui/Fold";
import Notice from "../ui/Notice";
import Select from "../ui/Select";
import SettingRow from "../ui/SettingRow";
import Spinner from "../ui/Spinner";
import type { PdfMethodChoice } from "./review-setup/usePdfMethod";

/** How this review reads its PDFs, folded away while it follows the default.
 *  A failed check shows outside the fold. */
export default function ReviewPdfOptions({
  pdf,
  multiple = false,
  named = false,
  disabled,
  localOnly = false,
}: {
  pdf: PdfMethodChoice;
  multiple?: boolean;
  /** The file row already names a method that isn't the default. */
  named?: boolean;
  /** The workflow reads PDFs on this computer, never with a model. */
  localOnly?: boolean;
  disabled: boolean;
}) {
  // Going back to the default leaves the fold open under the pointer.
  const [open] = useState(!!pdf.own);
  const label = multiple ? "Read these PDFs with" : "Read this PDF with";
  return (
    <div className="review-more-options">
      <Fold
        title="More options"
        detail={named ? undefined : pdf.own}
        open={open}
      >
        <SettingRow
          label={label}
          description={
            pdf.loading && <Spinner inline label="Checking PDF method…" />
          }
        >
          <div className="review-row-control">
            <Select
              label={label}
              value={pdf.method}
              placeholder="Workflow’s default"
              disabled={disabled}
              align="end"
              className="min-w-0 flex-1"
              options={REVIEW_PDF_METHODS.filter(
                (method) =>
                  !localOnly || method.value !== PDF_METHODS.model.value,
              ).map((method) => ({
                ...method,
                badge:
                  method.value === pdf.defaultMethod ? "Default" : undefined,
              }))}
              onChange={pdf.choose}
            />
          </div>
        </SettingRow>
      </Fold>
      {pdf.error && (
        <Notice
          role="alert"
          tone="error"
          title="Couldn’t check the PDF method."
          action={
            <Button size="sm" onClick={pdf.retry}>
              Retry
            </Button>
          }
        >
          <p>{pdf.error}</p>
        </Notice>
      )}
    </div>
  );
}
