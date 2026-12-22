export const REVIEW_TUTORIAL_STEPS = [
  {
    id: "start",
    title: "Start a review",
    body: "Click Review. This example uses a made-up paper, so you don’t need a file, and no model is called.",
    target: '[data-review-tour="new-review"]',
    interaction: true,
    prompt: "Click Review",
  },
  {
    id: "document",
    title: "The document",
    body: "The example paper is already selected. For your own review, choose your file here.",
    target: "#review-input",
    next: "Next",
  },
  {
    id: "workflow",
    title: "The workflow",
    body: "Paper Review reads the paper, then picks specialist reviewers for its subject and methods. You can choose a different workflow here.",
    target: "#review-workflow",
    next: "Next",
  },
  {
    id: "instructions",
    title: "Additional instructions",
    body: "Tell the reviewers what to focus on. The example already has a note, which you can edit. This field is optional.",
    target: "#review-note",
    interaction: true,
    next: "Next",
  },
  {
    id: "models",
    title: "Models",
    body: "One model runs the whole review. Click it to change the model or its thinking level, or add another model. This example uses a stand-in model.",
    target: '[data-review-tour="models"]',
    next: "Next",
  },
  {
    id: "previewAction",
    title: "Check before starting",
    body: "The bar at the bottom sums up the review and holds Start review. For your own reviews it also shows the estimated use and your limits. Details lists the review’s steps, the model for each, and what each step can read.",
    target: '[data-review-tour="preview"]',
    interaction: true,
    prompt: "Click Details",
  },
  {
    id: "preview",
    title: "Start the review",
    body: "Check your instructions and what each step can read, then click Start review. In this example, nothing is sent to a model.",
    target: '[data-review-tour="run-preview"]',
    actionTarget: '[data-review-tour="start-review"]',
    interaction: true,
    prompt: "Click Start review",
  },
  {
    id: "running",
    title: "The review is running",
    body: "Pipeline prepares the paper and picks specialists for it, then runs the fixed reviewers and the specialists at the same time. You can leave while it runs. Click Home in the sidebar (the house icon if the sidebar is collapsed).",
    target: '[data-review-tour="sidebar-home"]',
    externalTarget: true,
    interaction: true,
    prompt: "Click Home in the sidebar",
  },
  {
    id: "away",
    title: "Running reviews stay on Home",
    body: "Click the running review to go back to it.",
    target: '[data-review-tour="resume-review"]',
    interaction: true,
    prompt: "Click the running review",
  },
  {
    id: "resumed",
    title: "Back to the review",
    body: "The review kept running while you were away. Skip ahead to the last steps.",
    target: '[data-testid="review-run-content"]',
    next: "Skip ahead",
  },
  {
    id: "validation",
    title: "Checking and ranking",
    body: "Pipeline groups related comments from all the reviewers and checks each group against the paper. An editor ranks the findings and picks the revisions to address first. Pipeline checks the quotations against the extracted text.",
    target: '[data-testid="review-run-content"]',
    next: "Finish the run",
  },
  {
    id: "results",
    title: "The report",
    body: "The report opens when the review finishes. Your own reports are saved in Review history. This example isn’t. Two quotes in this report need checking. Click Findings to see the evidence behind each comment.",
    target: '[data-review-tour="report-issues"]',
    interaction: true,
    prompt: "Click Findings",
  },
  {
    id: "finding",
    title: "Open a finding",
    body: "Open the first finding to see why the reviewer questions the reported return of $2.30.",
    // The first finding's row, which a wide report lists beside the detail
    // pane and a narrow one opens in place.
    target: '[data-review-issue="return-arithmetic"]',
    interaction: true,
    prompt: "Click the highlighted finding",
  },
  {
    id: "evidence",
    title: "Check the evidence",
    body: "Click the page 6 citation to check the calculation against the paper.",
    target: '[aria-label="View Page 6 evidence"]',
    interaction: true,
    prompt: "Click the page citation",
  },
  {
    id: "sources",
    title: "Sources",
    body: "Page 6 of the paper is open, so you can check the calculation against it. Sources also has the document overview and each reviewer’s full report.",
    // A wide report opens the page beside the finding; a narrower one
    // switches to Sources.
    target:
      '[data-review-tour="source-pane"], [id$="-panel-sources"]:not([hidden])',
    next: "Explore on your own",
  },
] as const;
export type ReviewTutorialStep = (typeof REVIEW_TUTORIAL_STEPS)[number];
export const TUTORIAL_STEP = Object.fromEntries(
  REVIEW_TUTORIAL_STEPS.map((step, index) => [step.id, index]),
) as Record<ReviewTutorialStep["id"], number>;
