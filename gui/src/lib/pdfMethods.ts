// The names researchers see for the ways to read a PDF. New review, Settings
// and the Workflow designer all take their labels from here. The values are
// stored in settings and workflows and never change.

export interface PdfMethod {
  /** Stored in settings, workflows and a review's own choice. */
  value: string;
  label: string;
  /** What the method means for the text a reviewer gets. */
  description: string;
}

/** The four methods Settings offers, from the default to the plainest. */
export const PDF_METHODS = {
  auto: {
    value: "auto",
    label: "Automatic",
    description:
      "Uses the Full Parser if it’s installed. Otherwise, your model reads the PDF.",
  },
  parser: {
    value: "paddleocr-vl-full",
    label: "Full Parser",
    description: "Runs on this computer. Reads scans and page layout.",
  },
  model: {
    value: "llm",
    label: "Your model",
    description:
      "Reads scans, equations, and tables. Uses model calls, which an API connection bills.",
  },
  text: {
    value: "pdftotext",
    label: "Text layer",
    description: "Fast. Uses the text already in the PDF.",
  },
} as const satisfies Record<string, PdfMethod>;

/** What New review offers: a review names its method, never "Automatic". */
export const REVIEW_PDF_METHODS: readonly PdfMethod[] = [
  PDF_METHODS.text,
  PDF_METHODS.parser,
  PDF_METHODS.model,
];

/** What a workflow can ask for. The empty value follows Settings. */
export const WORKFLOW_PDF_METHODS: readonly PdfMethod[] = [
  {
    value: "",
    label: "Use Settings",
    description: "Uses the method chosen in Settings.",
  },
  // Saved workflows can hold "auto", which also follows Settings.
  {
    value: "auto",
    label: PDF_METHODS.auto.label,
    description: "Uses the method chosen in Settings.",
  },
  {
    value: "local",
    label: "On this computer",
    description:
      "Uses the Full Parser if it’s installed. Otherwise, it uses the text layer. The PDF is never sent to a model.",
  },
  PDF_METHODS.model,
  PDF_METHODS.parser,
  { ...PDF_METHODS.text, description: "Fast. Equations are lost." },
];
