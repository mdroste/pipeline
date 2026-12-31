import { useEffect, useRef, useState } from "react";
import { appEvents } from "../lib/appEvents";
import { displayPath } from "../lib/displayPath";
import type { Workspace } from "../lib/workbench/sessionTypes";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { Button, EmptyState, Fold, Notice, Skeleton } from "../ui";
import { restoreProject } from "./projectActions";
import { dateTimeLabel, relativeTime } from "../lib/time";

/** Trash for projects. Archived records load only when the researcher opens
 * this section. */
export default function DeletedProjects() {
  const [open, setOpen] = useState(false);
  const fold = useRef<HTMLDetailsElement>(null);
  return (
    <Fold ref={fold} title="Trash" className="mt-4" onToggle={setOpen}>
      {/* A restored row goes away: return focus to the section. */}
      {open && (
        <DeletedProjectList
          onRestored={() => fold.current?.querySelector("summary")?.focus()}
        />
      )}
    </Fold>
  );
}

function DeletedProjectList({ onRestored }: { onRestored: () => void }) {
  const [projects, setProjects] = useState<Workspace[] | null>(null);
  const [error, setError] = useState<{ lead: string; detail: string } | null>(
    null,
  );
  const [pending, setPending] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let live = true;
    setError(null);
    void workspaceClient
      .listWorkspaces(true)
      .then(({ workspaces }) => {
        if (live) setProjects(workspaces.filter((item) => item.archivedAt));
      })
      .catch((cause) => {
        if (live)
          setError({
            lead: "Couldn’t load the projects in Trash.",
            detail: workbenchErrorMessage(cause),
          });
      });
    const off = appEvents.on("projects-changed", () =>
      setAttempt((n) => n + 1),
    );
    return () => {
      live = false;
      off();
    };
  }, [attempt]);
  const restore = async (project: Workspace) => {
    setPending(true);
    try {
      await restoreProject(project);
      onRestored();
    } catch (cause) {
      setError({
        lead: `Couldn’t restore “${project.name}”.`,
        detail: workbenchErrorMessage(cause),
      });
    } finally {
      setPending(false);
    }
  };
  if (error)
    return (
      <Notice
        tone="error"
        role="alert"
        className="my-2"
        title={error.lead}
        action={
          <Button size="sm" onClick={() => setAttempt((n) => n + 1)}>
            Retry
          </Button>
        }
      >
        {error.detail}
      </Notice>
    );
  if (!projects)
    return <Skeleton label="Loading Trash…" lines={2} className="py-2" />;
  if (!projects.length) return <EmptyState compact title="Trash is empty." />;
  return (
    <ul>
      {projects.map((project) => (
        <li className="project-picker-row gap-3 py-3" key={project.id}>
          <div className="project-picker-info">
            <span className="project-picker-name">{project.name}</span>
            <span className="project-picker-subtitle">
              {project.archivedAt && (
                <>
                  <time
                    dateTime={project.archivedAt}
                    title={dateTimeLabel(project.archivedAt)}
                  >
                    Moved {relativeTime(project.archivedAt)}
                  </time>
                  {" · "}
                </>
              )}
              {displayPath(project.root) ?? "No folder attached"}
            </span>
          </div>
          <Button
            size="sm"
            aria-label={`Restore ${project.name}`}
            disabled={pending}
            onClick={() => void restore(project)}
          >
            Restore
          </Button>
        </li>
      ))}
    </ul>
  );
}
