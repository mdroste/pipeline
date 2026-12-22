/** Shared user-facing workspace metadata. Keep navigation and Help sourced
 * from this table so optional views cannot drift into contradictory copy. */
export const REPORT_WORKSPACE_TABS = [
  {
    id: "report",
    label: "Report",
    description: "The combined write-up from all the reviewers.",
  },
  {
    id: "issues",
    label: "Findings",
    description:
      "Search findings, check evidence, and add notes. In a project, choose which findings to revise.",
  },
  {
    id: "sources",
    label: "Sources",
    description:
      "The paper, its figures and tables, and each reviewer's full response.",
  },
  {
    id: "provenance",
    label: "Details",
    description: "The models, usage, and quality checks for this review.",
  },
  {
    id: "runlog",
    label: "Activity log",
    description:
      "What each step did and how long it took. Appears when the review saved its log.",
  },
] as const;
