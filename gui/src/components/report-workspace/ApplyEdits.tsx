// Puts a prose edit's accepted changes into a project's LaTeX as an assistant
// edit. The dialog plans them first: which paper, how many go in, and which
// are left to make by hand. Nothing in the project changes until the
// researcher accepts the assistant edit there.
import { useEffect, useMemo, useState } from "react";
import { appEvents } from "../../lib/appEvents";
import { editName } from "../../lib/editPresentation";
import { underRoot } from "../../lib/project-overview/projectPaths";
import type { EditChoice, EditSet } from "../../lib/reviewTypes";
import { router } from "../../lib/router";
import { stageOutputEdits } from "../../lib/stageOutputEdits";
import {
  studioClient,
  type EditRefusal,
  type ReviewEditPlan,
} from "../../lib/studioClient";
import { releaseClient } from "../../lib/workbench/releaseClient";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import { workspaceClient } from "../../lib/workbench/workspaceClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import { InlineMathText } from "../report-viewer/CompactMarkdown";
import { editDecisions } from "./findingNotes";

const REASONS: Record<EditRefusal, string> = {
  notFound: "The LaTeX reads differently here",
  several: "The LaTeX has this passage more than once",
  reference: "Changes a citation or cross-reference",
  macro: "Changes text that a LaTeX command prints",
  note: "A footnote sits inside the passage",
  formula: "Changes a formula",
  formatting: "Formatting or a comment sits inside the passage",
  overlap: "Another accepted edit changes the same text",
};

const counted = (count: number, one: string) =>
  `${count} ${one}${count === 1 ? "" : "s"}`;

const fileName = (path: string) => path.split(/[\\/]/).pop() || path;

interface Props {
  runId: string;
  set: EditSet;
  /** The reviewed file, and the project it was sent from, if any. */
  inputPath: string;
  projectId?: string;
  handoffId?: string | null;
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
      const [{ accepted }, { workspaces }, sender] = await Promise.all([
        editDecisions(runId, set),
        workspaceClient.listWorkspaces(false),
        handoffId && !projectId
          ? releaseClient.reviewProject(handoffId).catch(() => null)
          : null,
      ]);
      if (!live) return;
      const projects = workspaces.filter(
        (item) => item.root && !item.missingRootAt && !item.archivedAt,
      );
      const mine =
        projects.find((item) => item.id === (projectId ?? sender)) ??
        projects.find((item) => underRoot(inputPath, item.root!)) ??
        (projects.length === 1 ? projects[0] : undefined);
      setProject(mine?.id ?? "");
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
        if (live) setError(workbenchErrorMessage(cause));
      },
    );
    return () => {
      live = false;
    };
  }, [project, accepted, root, runId, attempt]);

  // Each edit with a place left out, once, with the first reason.
  const left = useMemo(
    () =>
      set.edits.flatMap((edit, index) => {
        const places =
          plan?.unplaced.filter((item) => item.edit === edit.id) ?? [];
        if (!places.length) return [];
        const pages = [
          ...new Set(places.flatMap((item) => (item.page ? [item.page] : []))),
        ];
        return [
          {
            edit,
            number: index + 1,
            where: pages.length
              ? `${pages.length > 1 ? "pp." : "p."} ${pages.join(", ")}`
              : "",
            reason: places[0].reason,
          },
        ];
      }),
    [plan, set],
  );

  const placed = plan?.placed.length ?? 0;
  const propose = async () => {
    if (!plan || busy) return;
    setBusy(true);
    setError("");
    try {
      const editId = await stageOutputEdits(
        project,
        `${counted(placed, "change")} from the Deslopify review of ${fileName(inputPath)}`,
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
            {placed
              ? `Propose ${counted(placed, "change")}`
              : "Propose changes"}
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
      ) : !start.projects.length ? (
        <p>
          Create a project with the folder that holds your LaTeX, then try
          again.
        </p>
      ) : (
        <>
          <Field label="Project">
            <Select
              label="Project"
              className="w-full"
              placeholder="Choose a project"
              disabled={busy}
              value={project}
              onChange={(id) =>
                choose(() => {
                  setProject(id);
                  setRoot(null);
                })
              }
              options={start.projects.map((item) => ({
                value: item.id,
                label: item.name,
              }))}
            />
          </Field>
          {plan && plan.roots.length > 1 && (
            <Field label="Paper">
              <Select
                label="Paper"
                className="w-full"
                disabled={busy}
                value={plan.root ?? ""}
                onChange={(path) => choose(() => setRoot(path))}
                options={plan.roots.map((path) => ({
                  value: path,
                  label: path,
                }))}
              />
            </Field>
          )}
          {project && !plan && !error && (
            <Spinner label="Finding the passages…" />
          )}
          {plan && !plan.root && <p>This project has no LaTeX paper.</p>}
          {plan?.root && (
            <p role="status">
              {placed
                ? `${counted(placed, "change")} in ${counted(plan.files.length, "file")}. Your files change only when you accept them in the project.`
                : "None of the accepted edits could be found in this paper."}
            </p>
          )}
          {left.length > 0 && (
            <section aria-label="Left to make by hand">
              <h3 className="text-ui-label font-semibold">
                Left to make by hand
              </h3>
              <ul className="mt-2 divide-y divide-line">
                {left.map(({ edit, number, where, reason }) => (
                  <li key={edit.id} className="py-2">
                    <span className="block">
                      {number}. <InlineMathText text={editName(edit)} />
                    </span>
                    <span className="block text-ui-meta text-ink-muted">
                      {[where, REASONS[reason]].filter(Boolean).join(" · ")}
                    </span>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </>
      )}
    </Dialog>
  );
}

function Field({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  return (
    <div>
      <div className="mb-1 text-ui-label">{label}</div>
      {children}
    </div>
  );
}

/** The report header's button for a prose edit. */
export default function ApplyEdits(props: Props) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button size="sm" aria-haspopup="dialog" onClick={() => setOpen(true)}>
        Apply to LaTeX…
      </Button>
      {open && <ApplyDialog {...props} onClose={() => setOpen(false)} />}
    </>
  );
}
