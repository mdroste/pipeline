// Picks the LaTeX a report works with: the project, and the paper when its
// folder has several. Apply to LaTeX and the author's own wording share it.
import type { ReactNode } from "react";
import type { LatexPaper } from "../../lib/latexPaper";
import { underRoot } from "../../lib/project-overview/projectPaths";
import type { ReviewEditPlan } from "../../lib/studioClient";
import { releaseClient } from "../../lib/workbench/releaseClient";
import type { Workspace } from "../../lib/workbench/sessionTypes";
import { workspaceClient } from "../../lib/workbench/workspaceClient";
import Select from "../../ui/Select";

/** Where a report came from, which says what project its paper is in. */
export interface ReportOrigin {
  /** The reviewed file, and the project it was sent from, if any. */
  inputPath: string;
  projectId?: string;
  handoffId?: string | null;
}

/** The projects with a folder, and the one that likely has the paper: the one
 *  chosen before, the one it was sent from, or the one that holds the file. */
export async function latexProjects(
  { inputPath, projectId, handoffId }: ReportOrigin,
  chosen: LatexPaper | null,
): Promise<{ projects: Workspace[]; likely: string }> {
  const [{ workspaces }, sender] = await Promise.all([
    workspaceClient.listWorkspaces(false),
    handoffId && !projectId
      ? releaseClient.reviewProject(handoffId).catch(() => null)
      : null,
  ]);
  const projects = workspaces.filter(
    (item) => item.root && !item.missingRootAt && !item.archivedAt,
  );
  const likely =
    projects.find((item) => item.id === chosen?.projectId) ??
    projects.find((item) => item.id === (projectId ?? sender)) ??
    projects.find((item) => underRoot(inputPath, item.root!)) ??
    (projects.length === 1 ? projects[0] : undefined);
  return { projects, likely: likely?.id ?? "" };
}

function Field({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <div className="mb-1 text-ui-label">{label}</div>
      {children}
    </div>
  );
}

export default function LatexPaperFields({
  projects,
  project,
  plan,
  disabled,
  onProject,
  onRoot,
}: {
  projects: Workspace[];
  /** The chosen project, or "". */
  project: string;
  /** Names the papers once the project has been read. */
  plan: Pick<ReviewEditPlan, "root" | "roots"> | null;
  disabled?: boolean;
  onProject: (id: string) => void;
  onRoot: (root: string) => void;
}) {
  if (!projects.length)
    return (
      <p>
        Create a project with the folder that holds your LaTeX, then try again.
      </p>
    );
  return (
    <>
      <Field label="Project">
        <Select
          label="Project"
          className="w-full"
          placeholder="Choose a project"
          disabled={disabled}
          value={project}
          onChange={onProject}
          options={projects.map((item) => ({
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
            disabled={disabled}
            value={plan.root ?? ""}
            onChange={onRoot}
            options={plan.roots.map((path) => ({ value: path, label: path }))}
          />
        </Field>
      )}
      {plan && !plan.root && <p>This project has no LaTeX paper.</p>}
    </>
  );
}
