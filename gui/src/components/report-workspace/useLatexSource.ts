// The LaTeX an author writes their own paragraph from. A review of LaTeX read it
// already. For one of a PDF it comes from the project and paper the author picked
// for the report, with one control to pick them. A Word file is its own source.
import {
  createElement,
  useCallback,
  useMemo,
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
import type { DocumentEdit, EditSet } from "../../lib/reviewTypes";
import { studioClient } from "../../lib/studioClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { notify } from "../DialogService";
import LatexSourceControl from "./LatexSourceControl";

export interface LatexSource {
  /** The LaTeX of an edit's paragraph, or null when it can't be found. Absent
   *  when there is no LaTeX to look in. */
  loadSource?: (edit: DocumentEdit) => Promise<string | null>;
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

export default function useLatexSource(
  runId: string | null,
  set: EditSet | null | undefined,
  manifest: RunManifest | null,
  /** The project the report was opened from. */
  projectId?: string,
): LatexSource {
  const [chosen, setChosen] = useState<{
    runId: string | null;
    paper: LatexPaper | null;
  }>(() => ({ runId, paper: runId ? savedPaper(runId) : null }));
  let { paper } = chosen;
  if (chosen.runId !== runId) {
    paper = runId ? savedPaper(runId) : null;
    setChosen({ runId, paper });
  }
  const choose = useCallback(
    (next: LatexPaper | null) => {
      if (!runId) return;
      savePaper(runId, next);
      setChosen({ runId, paper: next });
    },
    [runId],
  );
  // Only a whole paragraph is written anew from its LaTeX.
  const writes = !!runId && !!set?.edits.some((edit) => edit.whole);
  return useMemo(() => {
    if (!writes || !manifest?.input_path) return NONE;
    // Its edits go back into Word, as ReportHeader has it.
    if (/\.docx?$/i.test(manifest.input_path)) return NONE;
    if (readLatex(manifest))
      return { loadSource: async (edit) => edit.original, control: null };
    return {
      loadSource: paper ? (edit) => read(runId, paper, edit) : undefined,
      control: createElement(LatexSourceControl, {
        runId,
        origin: {
          inputPath: manifest.input_path,
          projectId,
          handoffId: manifest.input_identity?.review_handoff_id,
        },
        paper,
        onChoose: choose,
      }),
    };
  }, [writes, manifest, runId, projectId, paper, choose]);
}
