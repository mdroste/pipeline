// The report's one control for working with the paper's own LaTeX: which
// project and paper it is in. Opening a paragraph there asks the same question
// when nothing answers it yet.
import { useEffect, useState } from "react";
import type { LatexPaper } from "../../lib/latexPaper";
import { studioClient, type ReviewEditPlan } from "../../lib/studioClient";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import LatexPaperFields, {
  latexProjects,
  type ReportOrigin,
} from "./LatexPaperFields";

interface Props {
  runId: string;
  origin: ReportOrigin;
  paper: LatexPaper | null;
  onChoose: (paper: LatexPaper | null) => void;
}

interface ControlProps extends Props {
  /** Without the button: a review of LaTeX only needs the question. */
  hidden?: boolean;
  /** Something is waiting for a paper, so the question is open. */
  asked?: boolean;
  /** The question was answered or closed. */
  onAsked?: () => void;
}

function PaperDialog({
  runId,
  origin,
  paper,
  onChoose,
  onClose,
}: Props & { onClose: () => void }) {
  const [projects, setProjects] = useState<Workspace[] | null>(null);
  const [project, setProject] = useState("");
  const [root, setRoot] = useState<string | null>(paper?.root ?? null);
  const [plan, setPlan] = useState<ReviewEditPlan | null>(null);
  const [error, setError] = useState("");

  useEffect(() => {
    let live = true;
    latexProjects(origin, paper).then(
      (found) => {
        if (!live) return;
        setProjects(found.projects);
        setProject(found.likely);
        if (found.likely !== paper?.projectId) setRoot(null);
      },
      (cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      },
    );
    return () => {
      live = false;
    };
    // The dialog is mounted anew each time it opens.
  }, []);

  useEffect(() => {
    if (!project) return;
    let live = true;
    setPlan(null);
    // With no edits a plan only names the project's papers.
    studioClient.reviewEditPlan(project, runId, [], root).then(
      (made) => {
        if (live) setPlan(made);
      },
      (cause) => {
        if (!live) return;
        // The paper chosen before may be gone from the folder.
        if (root) setRoot(null);
        else setError(workbenchErrorMessage(cause));
      },
    );
    return () => {
      live = false;
    };
  }, [project, root, runId]);

  const choose = (next: LatexPaper | null) => {
    onChoose(next);
    onClose();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      title="Use LaTeX from a project"
      bodyClassName="space-y-4"
      footer={
        <>
          {paper && (
            <Button
              variant="quiet"
              className="mr-auto"
              onClick={() => choose(null)}
            >
              Don't use LaTeX
            </Button>
          )}
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={!plan?.root}
            onClick={() => choose({ projectId: project, root: plan!.root! })}
          >
            Use this LaTeX
          </Button>
        </>
      }
    >
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      {projects ? (
        <LatexPaperFields
          projects={projects}
          project={project}
          plan={plan}
          onProject={(id) => {
            setError("");
            setProject(id);
            setRoot(null);
          }}
          onRoot={setRoot}
        />
      ) : (
        !error && <Spinner label="Loading projects…" />
      )}
      {project && !plan && !error && <Spinner label="Reading the project…" />}
    </Dialog>
  );
}

export default function LatexSourceControl({
  hidden,
  asked,
  onAsked,
  ...props
}: ControlProps) {
  const [open, setOpen] = useState(false);
  const { paper } = props;
  return (
    <>
      {!hidden && (
        <Button
          size="sm"
          variant="quiet"
          aria-haspopup="dialog"
          onClick={() => setOpen(true)}
        >
          {paper
            ? `Using ${paper.root.split("/").pop()}…`
            : "Use LaTeX from a project…"}
        </Button>
      )}
      {(open || asked) && (
        <PaperDialog
          {...props}
          onClose={() => {
            setOpen(false);
            onAsked?.();
          }}
        />
      )}
    </>
  );
}
