import { useEffect, useMemo, useRef, useState } from "react";
import { projectClient } from "../lib/projectClient";
import { folderClient } from "../lib/projectFolders";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import { detectReportIssues, type Issue } from "../lib/issues";
import { listProjectReviewLinks } from "../lib/workbench/releaseClient";
import {
  reviewsForProject,
  type ProjectReviewLink,
} from "../lib/project-overview/projectPaths";
import {
  findingSearchEntries,
  folderFileEntries,
  projectSearchEntries,
  type ResearchSearchEntry,
  type DocumentSearchSource,
} from "../lib/researchSearch";
import type { Workspace } from "../lib/workbench/sessionTypes";
import type { RunSummary } from "../lib/reviewTypes";

const SHOW_EVERY_MS = 150;

/** Bounded, read-only discovery. Keystrokes filter the loaded records locally. */
export default function useResearchSearch(
  projects: Workspace[],
  runs: RunSummary[],
  projectId: string | null,
) {
  const [attempt, setAttempt] = useState(0);
  const [limit, setLimit] = useState(50);
  const [content, setContent] = useState<{
    entries: ResearchSearchEntry[];
    notices: string[];
    loading: boolean;
    links: Record<string, ProjectReviewLink[]>;
    /** Where each project's folders are, for matching its reviews. */
    roots: Record<string, string[]>;
    documents: DocumentSearchSource[];
  }>({
    entries: [],
    notices: [],
    loading: true,
    links: {},
    roots: {},
    documents: [],
  });
  const [findings, setFindings] = useState<{
    entries: ResearchSearchEntry[];
    notices: string[];
    loading: boolean;
  }>({ entries: [], notices: [], loading: true });
  const scopedProjects = useMemo(
    () => projects.filter((p) => !projectId || p.id === projectId),
    [projects, projectId],
  );
  useEffect(() => {
    let live = true;
    const pending = [...scopedProjects];
    const next: typeof content = {
      entries: [],
      notices: [],
      loading: true,
      links: {},
      roots: {},
      documents: [],
    };
    setContent({
      entries: [],
      notices: [],
      loading: true,
      links: {},
      roots: {},
      documents: [],
    });
    // Each update rebuilds the search's index, so projects that load together
    // are shown together.
    let shown = 0;
    const show = (loading: boolean) => {
      shown = performance.now();
      setContent({
        ...next,
        entries: [...next.entries],
        notices: [...next.notices],
        links: { ...next.links },
        roots: { ...next.roots },
        documents: [...next.documents],
        loading,
      });
    };
    const worker = async () => {
      while (live && pending.length) {
        const project = pending.shift()!;
        const [home, links, folders] = await Promise.allSettled([
          projectClient.home(project.id),
          listProjectReviewLinks(project.id),
          folderClient.list(project.id),
        ]);
        if (!live) return;
        const further =
          folders.status === "fulfilled"
            ? folders.value.filter((folder) => !folder.main && folder.root)
            : [];
        next.roots[project.id] = [
          ...(project.root ? [project.root] : []),
          ...further.map((folder) => folder.root!),
        ];
        for (const folder of further) {
          const files = await projectClient.home(folder.id).catch(() => null);
          if (!live) return;
          if (files?.inventory)
            next.entries.push(...folderFileEntries(project, folder, files));
          else
            next.notices.push(
              `${project.name}: file names in ${folder.name} unavailable.`,
            );
        }
        if (home.status === "fulfilled") {
          next.entries.push(...projectSearchEntries(project, home.value));
          for (const { paper, revision } of home.value.papers) {
            if (!paper.archived && revision)
              next.documents.push({ project, title: paper.title, revision });
          }
          const inventory = home.value.inventory?.body;
          for (const warning of inventory?.warnings ?? [])
            next.notices.push(`${project.name}: ${warning}`);
          const unsaved = home.value.papers.filter(
            ({ paper, revision }) => !paper.archived && !revision,
          ).length;
          if (unsaved)
            next.notices.push(
              `${project.name}: ${unsaved} documents have no saved version to search.`,
            );
          if (project.root && !inventory)
            next.notices.push(
              `${project.name}: file names unavailable. Refresh Files in the project.`,
            );
          else if (inventory && !inventory.complete)
            next.notices.push(
              `${project.name}: saved file list is incomplete.`,
            );
          if (home.value.notes.length >= 500 || home.value.papers.length >= 500)
            next.notices.push(
              `${project.name}: only the first 500 records of each type are available.`,
            );
        } else
          next.notices.push(
            `${project.name}: documents, notes, and file names unavailable.`,
          );
        if (links.status === "fulfilled") next.links[project.id] = links.value;
        else
          next.notices.push(
            `${project.name}: review links unavailable; project review matches may be incomplete.`,
          );
        if (performance.now() - shown >= SHOW_EVERY_MS) show(true);
      }
    };
    void Promise.all([worker(), worker(), worker()]).then(() => {
      if (live) show(false);
    });
    return () => {
      live = false;
    };
  }, [scopedProjects, attempt]);
  const runProjects = useMemo(() => {
    const map = new Map<string, Workspace>();
    for (const project of scopedProjects)
      for (const run of reviewsForProject(
        runs,
        content.roots[project.id] ?? project.root,
        content.links[project.id] ?? [],
      ))
        if (!map.has(run.run_id)) map.set(run.run_id, project);
    return map;
  }, [scopedProjects, runs, content.links, content.roots]);
  const scopedRuns = useMemo(
    () =>
      runs
        .filter((run) => !projectId || runProjects.has(run.run_id))
        .sort((a, b) => (b.created ?? "").localeCompare(a.created ?? "")),
    [runs, projectId, runProjects],
  );
  // Findings read so far, by run, so showing more reads only the new reports.
  // A failed read is kept as null until Retry.
  const reports = useRef<{
    attempt: number;
    issues: Map<string, Issue[] | null>;
  }>({ attempt, issues: new Map() });
  useEffect(() => {
    let live = true;
    if (reports.current.attempt !== attempt)
      reports.current = { attempt, issues: new Map() };
    const read = reports.current.issues;
    const wanted = scopedRuns.slice(0, limit);
    const collect = () => {
      const entries: ResearchSearchEntry[] = [];
      const notices: string[] = [];
      for (const run of wanted) {
        if (!read.has(run.run_id)) continue;
        const issues = read.get(run.run_id);
        if (issues)
          entries.push(
            ...findingSearchEntries(
              run.run_id,
              run.title || run.input_name,
              issues,
              runProjects.get(run.run_id),
            ),
          );
        else
          notices.push(`Findings unavailable: ${run.title || run.input_name}.`);
      }
      return { entries, notices };
    };
    if (content.loading) {
      setFindings({ entries: [], notices: [], loading: true });
      return () => {
        live = false;
      };
    }
    setFindings({ ...collect(), loading: true });
    const pending = wanted.filter((run) => !read.has(run.run_id));
    const worker = async () => {
      while (live && pending.length) {
        const run = pending.shift()!;
        try {
          const report = await reviewHistoryClient.report({
            runId: run.run_id,
          });
          if (!live) return;
          read.set(run.run_id, detectReportIssues(report) ?? []);
        } catch {
          if (!live) return;
          read.set(run.run_id, null);
        }
      }
    };
    void Promise.all([worker(), worker(), worker()]).then(() => {
      if (live) setFindings({ ...collect(), loading: false });
    });
    return () => {
      live = false;
    };
  }, [scopedRuns, runProjects, content.loading, attempt, limit]);
  // Stable while nothing loads, so App search's memos hold across keys.
  const entries = useMemo(
    () => [...content.entries, ...findings.entries],
    [content.entries, findings.entries],
  );
  const notices = useMemo(
    () => [...content.notices, ...findings.notices],
    [content.notices, findings.notices],
  );
  return {
    entries,
    notices,
    loading: content.loading || findings.loading,
    runProjects,
    documents: content.documents,
    contentLoading: content.loading,
    scopedProjects,
    more: scopedRuns.length > limit,
    limit,
    loadMore: () => setLimit((n) => n + 50),
    retry: () => setAttempt((n) => n + 1),
  };
}
