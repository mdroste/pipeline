// Development-only fakes for the Dashboard sections added with the section
// library: paper stages, writing counts, runs, the reading queue, Zotero,
// new papers and the weekly digest.
export function dashboardFixture(workspaceId: string, index: any[]): Record<string, unknown> {
  const day = (back: number) => {
    const d = new Date(Date.now() - back * 86_400_000);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
  };
  const due = day(-12);
  index[0].submission = { stage: "revise_resubmit", journal: "Journal of Labor Economics", submittedOn: "2026-06-02", dueOn: due, stageSince: "2026-11-20" };
  const days: Record<string, number> = {};
  for (let i = 30, words = 9100; i >= 0; i--) if (i % 3 !== 1) days[day(i)] = words += 120 + ((i * 37) % 400);
  const recent = new Date(Date.now() - 3 * 3_600_000).toISOString();
  return {
    workbench_project_index: index,
    workbench_writing_progress: [{ workspaceId, days }],
    workbench_recent_executions: [
      { id: "r1", workspaceId, adapter: "stata", command: ["stata-mp", "-b", "do", "code/02_estimates.do"], outcome: "failed", startedAt: recent, endedAt: recent, exitStatus: 1, createdAt: recent },
      { id: "r2", workspaceId, adapter: "python", command: ["python", "code/figures.py"], outcome: "completed", startedAt: recent, endedAt: recent, exitStatus: 0, createdAt: recent },
      { id: "r3", workspaceId, adapter: "r", command: ["Rscript", "code/robustness.R"], outcome: "completed", startedAt: "2026-12-15T10:00:00Z", endedAt: "2026-12-15T10:05:00Z", exitStatus: 0, createdAt: "2026-12-15T10:00:00Z" },
    ],
    workbench_reading_queue: [
      { id: "a1", workspaceId, title: "Minimum wage spillovers across state borders", provider: "explicit_url", retrievedAt: "2026-12-16T10:00:00Z", url: null },
    ],
    workbench_zotero_recent: [
      { key: "ZK2A9C3D", title: "Monopsony in labor markets: a review", authors: "Card", year: "2022", added: "2026-12-18T09:00:00Z", doi: "10.1257/jel.20211611", url: null },
    ],
    dashboard_papers: {
      works: [
        { id: "arXiv:2612.01234v1", title: "Employment effects of local minimum wages: new border evidence", authors: "Ada Lovelace and Bo Li", venue: "", date: day(2), url: "https://arxiv.org/abs/2612.01234v1", doi: null, source: "arXiv" },
        { id: "arXiv:2612.00987v1", title: "Spillovers in county-pair designs", authors: "Cy Doe et al.", venue: "", date: day(5), url: "https://arxiv.org/abs/2612.00987v1", doi: null, source: "arXiv" },
      ],
      attribution: "Thank you to arXiv for use of its open access interoperability.",
      problems: [],
    },
    workbench_weekly_digest: {
      days: 7,
      since: "",
      projects: [
        { project: index[0].name, projectId: workspaceId, wordsAdded: 1840, notesAccepted: 2, notes: [], actionItemsCompleted: 3, actionItems: [], conversations: 4, conversationTitles: [], codeRuns: 5, failedRuns: 1 },
      ],
    },
    automation_result: null,
  };
}
