/** What Add section shows for each kind of section: one line on what it
 * lists, a small drawing, and the group it sits under. Labels live with the
 * kinds in layout.ts. */
import type { Kind } from "./layout";

export type Preview = "list" | "time" | "check" | "meter" | "bars";
export const about: Record<Kind, string> = {
  attention: "Edits, notes and runs waiting on you.",
  schedule: "Meetings and work blocks, in local time.",
  chats: "Recent conversations, by project.",
  actions: "Open items, due dates and GitHub issues.",
  commits: "Recent local commits in your projects.",
  usage: "Account limits and review token totals.",
  runs: "Running and recent automations.",
  discovery: "Discovery runs and the projects they propose.",
  projects: "Each project's next task or latest activity.",
  pipeline: "Each paper's stage, journal and revision date.",
  writing: "Words added to each paper, day by day.",
  reading: "Papers waiting to be read, and new Zotero items.",
  tasks: "Open Todoist tasks and Trello cards.",
  citations: "New papers that cite your work.",
  papers: "Recent arXiv and OpenAlex papers on a topic.",
  deadlines: "Grants, submissions, reports and other dates.",
  code: "Latest Stata, R and Python runs.",
  capture: "File a note or action item in a project.",
  review: "What happened this week across projects.",
};
export const preview: Record<Kind, Preview> = {
  attention: "list",
  schedule: "time",
  chats: "list",
  actions: "check",
  commits: "list",
  usage: "meter",
  runs: "list",
  discovery: "list",
  projects: "list",
  pipeline: "list",
  writing: "bars",
  reading: "list",
  tasks: "check",
  citations: "list",
  papers: "list",
  deadlines: "time",
  code: "list",
  capture: "check",
  review: "bars",
};
export const groups: { label: string; kinds: Kind[] }[] = [
  {
    label: "Projects and writing",
    kinds: ["projects", "pipeline", "writing", "commits", "code", "capture"],
  },
  {
    label: "Reading and literature",
    kinds: ["reading", "papers", "citations", "discovery"],
  },
  {
    label: "Planning",
    kinds: ["attention", "actions", "tasks", "schedule", "deadlines"],
  },
  { label: "Activity", kinds: ["chats", "runs", "usage", "review"] },
];
