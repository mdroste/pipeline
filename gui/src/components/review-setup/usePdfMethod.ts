// How one review reads its PDFs: the default from Settings or the workflow,
// and this review's own choice.
import { useEffect, useState } from "react";
import { REVIEW_PDF_METHODS } from "../../lib/pdfMethods";
import type { RunModelOverrides } from "../../lib/reviewModelTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { useReviewSetupEnvironment } from "../reviewSetupEnvironment";

/** The run's overrides without its own PDF choice, so the workflow's default shows through. */
function withoutPdfMethod(value: RunModelOverrides | null) {
  if (!value) return null;
  // A Pangram price says nothing about how the PDF is read.
  const { extraction_method: _ignored, pangram: _pangram, ...rest } = value;
  return !rest.review && !rest.agents.length && !rest.merge_agent ? null : rest;
}

export interface PdfMethodChoice {
  /** The method in use, or "" until the default is known. */
  method: string;
  defaultMethod?: string;
  /** This review's own method by name, when it isn't the default. */
  own: string | null;
  loading: boolean;
  error: string | null;
  retry: () => void;
  choose: (method: string) => void;
}

export function usePdfMethod({
  path,
  value,
  onChange,
  refreshKey,
}: {
  /** The first chosen PDF; without one nothing is checked. */
  path?: string;
  value: RunModelOverrides | null;
  onChange: (value: RunModelOverrides | null) => void;
  refreshKey: number;
}): PdfMethodChoice {
  const [options, setOptions] = useState<{ method: string } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const environment = useReviewSetupEnvironment();
  const base = withoutPdfMethod(value);
  const baseKey = JSON.stringify(base);
  useEffect(() => {
    let active = true;
    setOptions(null);
    setError(null);
    if (!path) return;
    void environment
      .pdfOptions({
        runParallelOverrides: base,
      })
      .then((result) => {
        if (active) setOptions(result);
      })
      .catch((cause) => {
        if (active) setError(workbenchErrorMessage(cause));
      });
    return () => {
      active = false;
    };
    // `base` is captured through `baseKey`; picking a PDF method doesn't refetch.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [baseKey, path, refreshKey, attempt, environment]);
  const defaultMethod = options?.method;
  const chosen = value?.extraction_method;
  const choose = (method: string) => {
    const next = {
      ...(value ?? {
        agents: [],
        model_overrides: {},
        effort_overrides: {},
      }),
      // Choosing the workflow's own default follows the workflow again.
      extraction_method: method === defaultMethod ? undefined : method,
    };
    onChange(
      !next.review &&
        !next.agents.length &&
        !next.merge_agent &&
        !next.extraction_method
        ? null
        : next,
    );
  };
  return {
    method: chosen ?? defaultMethod ?? "",
    defaultMethod,
    own:
      chosen && chosen !== defaultMethod
        ? (REVIEW_PDF_METHODS.find((method) => method.value === chosen)
            ?.label ?? chosen)
        : null,
    loading: !!path && !options && !error,
    error,
    retry: () => setAttempt((count) => count + 1),
    choose,
  };
}
