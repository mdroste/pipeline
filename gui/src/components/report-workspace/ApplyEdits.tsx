// Puts a prose edit's accepted changes into a project's LaTeX as an assistant
// edit. The dialog plans them first: which paper, how many go in, which are
// left to make by hand, and what a paragraph the author wrote no longer has.
// Nothing in the project changes until the researcher accepts the assistant
// edit there.
import { Fragment, useEffect, useMemo, useState, type ReactNode } from "react";
import { appEvents } from "../../lib/appEvents";
import { editName } from "../../lib/editPresentation";
import { REFUSALS, savedPaper } from "../../lib/latexPaper";
import { editNumbers } from "../../lib/reading";
import type { DocumentEdit, EditChoice, EditSet } from "../../lib/reviewTypes";
import { router } from "../../lib/router";
import { stageOutputEdits } from "../../lib/stageOutputEdits";
import { studioClient, type ReviewEditPlan } from "../../lib/studioClient";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import { InlineMathText } from "../report-viewer/CompactMarkdown";
import { editDecisions, useDecisionRevision } from "./findingNotes";
import LatexPaperFields, {
  latexProjects,
  type ReportOrigin,
} from "./LatexPaperFields";
import { fileName, plural } from "../../lib/format";

interface Props extends ReportOrigin {
  runId: string;
  set: EditSet;
}

/** An edit to look at, by the number the report gives it. */
interface Row {
  edit: DocumentEdit;
  number: number;
  /** "pp. 5, 8", or "" without pages. */
  where: string;
  detail: ReactNode;
}

const onPages = (pages: readonly (number | null | undefined)[]) => {
  const known = [...new Set(pages.filter((page) => !!page))];
  return known.length
    ? `${known.length > 1 ? "pp." : "p."} ${known.join(", ")}`
    : "";
};

function Rows({ heading, rows }: { heading: string; rows: Row[] }) {
  if (!rows.length) return null;
  return (
    <section aria-label={heading}>
      <h3 className="text-ui-label font-semibold">{heading}</h3>
      <ul className="mt-2 divide-y divide-line">
        {rows.map(({ edit, number, where, detail }) => (
          <li key={edit.id} className="py-2">
            <span className="block">
              {number}. <InlineMathText text={editName(edit)} />
            </span>
            <span className="block text-ui-meta text-ink-muted">
              {/* An edit without a name goes by its place. */}
              {where && !editName(edit).startsWith(where) && `${where} · `}
              {detail}
            </span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function ApplyDialog({
  runId,
  set,
  inputPath,
  projectId,
  handoffId,
  onClose,
}: Props & { onClose: () => void }) {
  const [start, setStart] = useState<{
    accepted: EditChoice[];
    projects: Workspace[];
  } | null>(null);
  const [project, setProject] = useState("");
  const [root, setRoot] = useState<string | null>(null);
  const [plan, setPlan] = useState<ReviewEditPlan | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    let live = true;
    void (async () => {
      // The paper the author wrote from, if they picked one in the report.
      const paper = savedPaper(runId);
      const [{ accepted }, { projects, likely }] = await Promise.all([
        editDecisions(runId, set),
        latexProjects({ inputPath, projectId, handoffId }, paper),
      ]);
      if (!live) return;
      setProject(likely);
      if (paper?.projectId === likely) setRoot(paper.root);
      setStart({ accepted, projects });
    })().catch((cause) => {
      if (live) setError(workbenchErrorMessage(cause));
    });
    return () => {
      live = false;
    };
  }, [runId, set, inputPath, projectId, handoffId]);

  const accepted = start?.accepted;
  useEffect(() => {
    if (!project || !accepted?.length) return;
    let live = true;
    setPlan(null);
    studioClient.reviewEditPlan(project, runId, accepted, root).then(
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
  }, [project, accepted, root, runId, attempt]);

  const [left, missing] = useMemo(() => {
    const numbers = editNumbers(set);
    const rows = (
      detail: (id: string) => Omit<Row, "edit" | "number"> | null,
    ) =>
      set.edits.flatMap((edit, index): Row[] => {
        const row = detail(edit.id);
        return row ? [{ edit, number: numbers[index], ...row }] : [];
      });
    return [
      // Each edit with a place left out, once, with the first reason.
      rows((id) => {
        const places = plan?.unplaced.filter((item) => item.edit === id) ?? [];
        return places.length
          ? {
              where: onPages(places.map((item) => item.page)),
              detail: REFUSALS[places[0].reason],
            }
          : null;
      }),
      // What a paragraph in the author's own words has no more.
      rows((id) => {
        const gone = plan?.placed.find((item) => item.edit === id)?.missing;
        return gone?.length
          ? {
              where: onPages([set.edits.find((edit) => edit.id === id)?.page]),
              detail: gone.map((item, index) => (
                <Fragment key={item}>
                  {index > 0 && ", "}
                  <InlineMathText text={item} verbatim />
                </Fragment>
              )),
            }
          : null;
      }),
    ];
  }, [plan, set]);

  const placed = plan?.placed.length ?? 0;
  const propose = async () => {
    if (!plan || busy) return;
    setBusy(true);
    setError("");
    try {
      const editId = await stageOutputEdits(
        project,
        `${plural(placed, "change")} from the Deslopify review of ${fileName(inputPath) || inputPath}`,
        plan.files.map(({ path, content, hash }) => ({
          source: { path, hash, content: "", checkpointId: null },
          content,
        })),
      );
      onClose();
      await router.navigate({
        page: "workspace",
        projectId: project,
        surface: "project",
        destination: "edits",
        editId,
      });
      appEvents.emit("workspace-destination", {
        workspaceId: project,
        tab: "edits",
      });
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
      setAttempt((value) => value + 1);
    } finally {
      setBusy(false);
    }
  };

  const choose = (change: () => void) => {
    setError("");
    setPlan(null);
    change();
  };
  return (
    <Dialog
      open
      onClose={onClose}
      dismissible={!busy}
      title="Apply to LaTeX"
      bodyClassName="space-y-4"
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button
            variant="primary"
            disabled={!placed || busy}
            aria-busy={busy}
            onClick={() => void propose()}
          >
            {placed ? `Propose ${plural(placed, "change")}` : "Propose changes"}
          </Button>
        </>
      }
    >
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      {!start ? (
        !error && <Spinner label="Loading projects…" />
      ) : !start.accepted.length ? (
        <p>Accept the edits you want first.</p>
      ) : (
        <>
          <LatexPaperFields
            projects={start.projects}
            project={project}
            plan={plan}
            disabled={busy}
            onProject={(id) =>
              choose(() => {
                setProject(id);
                setRoot(null);
              })
            }
            onRoot={(path) => choose(() => setRoot(path))}
          />
          {project && !plan && !error && (
            <Spinner label="Finding the passages…" />
          )}
          {plan?.root && (
            <p role="status">
              {placed
                ? `${plural(placed, "change")} in ${plural(plan.files.length, "file")}. Your files change only when you accept them in the project.`
                : !plan.done
                  ? "None of the accepted edits could be found in this paper."
                  : left.length
                    ? `This paper already has ${plural(plan.done, "change")}.`
                    : "This paper already has all the edits you accepted."}
            </p>
          )}
          <Rows heading="Left to make by hand" rows={left} />
          <Rows heading="Missing from your wording" rows={missing} />
        </>
      )}
    </Dialog>
  );
}

/** The report header's button for a prose edit. */
export default function ApplyEdits(props: Props) {
  const [open, setOpen] = useState(false);
  const revision = useDecisionRevision(open ? props.runId : null);
  return (
    <>
      <Button size="sm" aria-haspopup="dialog" onClick={() => setOpen(true)}>
        Apply to LaTeX…
      </Button>
      {open && (
        <ApplyDialog
          key={`${props.runId}:${revision}`}
          {...props}
          onClose={() => setOpen(false)}
        />
      )}
    </>
  );
}
