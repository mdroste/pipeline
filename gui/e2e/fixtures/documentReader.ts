import type { PaperRevision } from "../../src/lib/workbench/researchTypes";

const samplePaper =
  "Minimum wages and county-pair employment\n\nWe compare adjacent counties across state borders to estimate employment effects.\n\nTable 4 reports the event-study coefficients and confidence intervals. We investigate spillovers and changes in commuting patterns.";

/** Use ?segments=1 to check navigation between short segments in the sample paper. */
export function documentFixture(
  manuscript: { paper: { title: string }; revision: PaperRevision },
  segmented: boolean,
) {
  return {
    workbench_document_read: (args: { revisionId: string; start: number }) => {
      // This ASCII fixture has one byte per character.
      const start = args.start ?? 0;
      const end = segmented
        ? Math.min(start + 130, samplePaper.length)
        : samplePaper.length;
      return {
        revision: { ...manuscript.revision, id: args.revisionId },
        title: manuscript.paper.title,
        text: samplePaper.slice(start, end),
        start,
        end,
        totalBytes: samplePaper.length,
        pageCount: null,
        imageUrl: null,
        page: null,
      };
    },
    workbench_paper_search: ({
      revisionId,
      query,
      limit,
    }: {
      revisionId: string;
      query: string;
      limit: number;
    }) => {
      if (!query.trim()) return [];
      const hits = [];
      const source = samplePaper.toLowerCase();
      const needle = query.toLowerCase();
      let start = source.indexOf(needle);
      while (start >= 0 && hits.length < limit) {
        const end = start + needle.length;
        const excerpt = samplePaper.slice(
          samplePaper.lastIndexOf("\n", start) + 1,
          samplePaper.indexOf("\n", end) < 0
            ? undefined
            : samplePaper.indexOf("\n", end),
        );
        hits.push({
          revisionId,
          contentHash: manuscript.revision.contentHash,
          start,
          end,
          excerpt,
          line: samplePaper.slice(0, start).split("\n").length,
          page: null,
        });
        start = source.indexOf(needle, end);
      }
      return hits;
    },
  };
}
