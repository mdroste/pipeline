// The LaTeX behind a report's edits. An author writes their own paragraph from
// it, and opens a paragraph in it. A review of LaTeX read it already. For one
// of a PDF it comes from the project and paper the author picked for the
// report, with one control to pick them. A Word file is its own source.
import {
  createElement,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";
import {
  REFUSALS,
  savedPaper,
  savePaper,
  type LatexPaper,
} from "../../lib/latexPaper";
import type { RunManifest } from "../../lib/artifactTypes";
import { fileName } from "../../lib/format";
import type { DocumentEdit, EditSet } from "../../lib/reviewTypes";
import { router } from "../../lib/router";
import { studioClient, type ParagraphSource } from "../../lib/studioClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { notify } from "../DialogService";
import { latexProjects, type ReportOrigin } from "./LatexPaperFields";
import LatexSourceControl from "./LatexSourceControl";

export interface LatexSource {
  /** The LaTeX of an edit's paragraph, or null when it can't be found. Absent
   *  when there is no LaTeX to look in. */
  loadSource?: (edit: DocumentEdit) => Promise<string | null>;
  /** Opens an edit's paragraph in the project's LaTeX, at its line. It asks
   *  for the project when nothing says which. Absent for a Word file. */
  openSource?: (edit: DocumentEdit) => void;
  /** Picks the project; null where nothing needs it. */
  control: ReactNode;
}

const NONE: LatexSource = { control: null };

/** Whether the review read LaTeX, as `reviewed_edits` in
 *  commands/artifacts.rs decides it. */
const readLatex = (manifest: RunManifest) =>
  manifest.input_mode === "latex_project" ||
  manifest.input_interpretation === "latex_project" ||
  /\.tex$/i.test(manifest.input_path);

async function read(
  runId: string,
  { projectId, root }: LatexPaper,
  edit: DocumentEdit,
): Promise<string | null> {
  let problem: string;
  try {
    const found = await studioClient.reviewEditSource(
      projectId,
      runId,
      edit.id,
      root,
    );
    if (found.text) return found.text;
    problem = found.reason
      ? REFUSALS[found.reason]
      : "This project has no LaTeX paper";
  } catch (cause) {
    problem = workbenchErrorMessage(cause).replace(/\.$/, "");
  }
  notify(`${problem}. You start from the text of the review instead.`, "info");
  return null;
}

/** Says why the place that opened isn't quite the paragraph. */
const NEAR: Record<
  NonNullable<ParagraphSource["near"]>,
  (file: string) => string
> = {
  reworded: (file) =>
    `The LaTeX reads differently here. This is the closest paragraph, in ${file}.`,
  missing: (file) =>
    `This paragraph isn’t in the project’s LaTeX. It belongs about here, in ${file}.`,
  several: (file) =>
    `The LaTeX has this passage more than once. This is one of them, in ${file}.`,
};

/** Shows the paragraph of `edit` in the project's Files, at its line, or the
 *  closest one. When nothing is like it, `another` offers a different project
 *  or paper. */
async function open(
  runId: string,
  { projectId, root }: { projectId: string; root: string | null },
  edit: DocumentEdit,
  another: () => void,
  originProjectId?: string,
) {
  const visit = router.getSnapshot();
  let problem: string;
  try {
    const found = await studioClient.reviewEditSource(
      projectId,
      runId,
      edit.id,
      root,
    );
    if (router.getSnapshot() !== visit) return;
    if (found.path) {
      await router.navigate({
        page: "workspace",
        projectId,
        surface: "project",
        destination: "files",
        file: found.path,
        ...(found.line ? { fileLine: found.line } : {}),
        ...(found.near && {
          reportSource: {
            message: NEAR[found.near](fileName(found.path)),
            runId,
            editId: edit.id,
            originProjectId,
          },
        }),
      });
      return;
    }
    problem = found.root
      ? `This paragraph wasn’t found in ${fileName(found.root)} or the files it includes.`
      : "This project has no LaTeX paper.";
  } catch (cause) {
    problem = workbenchErrorMessage(cause);
  }
  if (router.getSnapshot() === visit)
    notify(problem, "info", { label: "Choose a project…", run: another });
}

export default function useLatexSource(
  runId: string | null,
  set: EditSet | null | undefined,
  manifest: RunManifest | null,
  /** The project the report was opened from. */
  projectId?: string,
  /** An edit returned from Files to choose a different source. */
  chooseFor?: string,
): LatexSource {
  const [chosen, setChosen] = useState<{
    runId: string | null;
    paper: LatexPaper | null;
  }>(() => ({ runId, paper: runId ? savedPaper(runId) : null }));
  // The edit whose paragraph is to open once a project is picked.
  const [asking, setAsking] = useState<DocumentEdit | null>(null);
  let { paper } = chosen;
  if (chosen.runId !== runId) {
    paper = runId ? savedPaper(runId) : null;
    setChosen({ runId, paper });
    setAsking(null);
  }
  const inputPath = manifest?.input_path;
  const handoffId = manifest?.input_identity?.review_handoff_id;
  const origin = useMemo<ReportOrigin | null>(
    () => (inputPath ? { inputPath, projectId, handoffId } : null),
    [inputPath, projectId, handoffId],
  );
  const followed = useRef<string | null>(null);
  useEffect(() => {
    if (!runId || !origin || !chooseFor) return;
    const edit = set?.edits.find((item) => item.whole && item.id === chooseFor);
    if (!edit) return;
    const target = JSON.stringify([runId, edit.id]);
    if (followed.current === target) return;
    followed.current = target;
    setAsking(edit);
  }, [runId, origin, chooseFor, set]);
  const openSource = useCallback(
    (edit: DocumentEdit) => {
      if (!runId || !origin) return;
      const visit = router.getSnapshot();
      const another = () => {
        if (router.getSnapshot() === visit) setAsking(edit);
      };
      if (paper) {
        void open(runId, paper, edit, another, projectId);
        return;
      }
      // The project it was sent from, or the one that holds the file.
      void latexProjects(origin, null).then(({ likely }) => {
        if (router.getSnapshot() !== visit) return;
        if (!likely) return another();
        return open(
          runId,
          { projectId: likely, root: null },
          edit,
          another,
          projectId,
        );
      }, another);
    },
    [runId, origin, paper, projectId],
  );
  const choose = useCallback(
    (next: LatexPaper | null) => {
      if (!runId) return;
      savePaper(runId, next);
      setChosen({ runId, paper: next });
      // What waited for the choice goes on with it.
      if (next && asking)
        void open(runId, next, asking, () => setAsking(asking), projectId);
    },
    [runId, asking, projectId],
  );
  const answered = useCallback(() => setAsking(null), []);
  // Only a whole paragraph is written anew from its LaTeX.
  const writes = !!runId && !!set?.edits.some((edit) => edit.whole);
  return useMemo(() => {
    if (!writes || !manifest?.input_path || !origin) return NONE;
    // Its edits go back into Word, as ReportHeader has it.
    if (/\.docx?$/i.test(manifest.input_path)) return NONE;
    const latex = readLatex(manifest);
    const control = createElement(LatexSourceControl, {
      runId,
      origin,
      paper,
      onChoose: choose,
      hidden: latex,
      asked: !!asking,
      onAsked: answered,
    });
    if (latex)
      return {
        loadSource: async (edit) => edit.original,
        openSource,
        // Its own text is the LaTeX, so only opening it needs a project.
        control: asking ? control : null,
      };
    return {
      loadSource: paper ? (edit) => read(runId, paper, edit) : undefined,
      openSource,
      control,
    };
  }, [
    writes,
    manifest,
    runId,
    origin,
    paper,
    choose,
    asking,
    answered,
    openSource,
  ]);
}
