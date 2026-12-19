import { useEffect, useRef, useState } from "react";
import { appEvents } from "../lib/appEvents";
import { displayPath } from "../lib/displayPath";
import type { Workspace } from "../lib/workbench/sessionTypes";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { Icon } from "../ui/icons";
import { Button, EmptyState, Notice, Skeleton } from "../ui";
import ReportIssueLink from "./ReportIssueLink";
import { restoreProject } from "./projectActions";
import { dateLabel } from "../lib/time";

/** Load archived records only when the researcher opens this section. */
export default function DeletedProjects() {
  const [open, setOpen] = useState(false);
  const toggle = useRef<HTMLButtonElement>(null);
  return (
    <div className="project-picker-chats">
      <button
        ref={toggle}
        type="button"
        className="project-picker-chat-toggle"
        aria-expanded={open}
        aria-controls="deleted-projects"
        onClick={() => setOpen(!open)}
      >
        <Icon name={open ? "chevron-down" : "chevron-right"} />
        Deleted projects
      </button>
      <div id="deleted-projects" hidden={!open}>
        {/* A restored row goes away: return focus to the section. */}
        {open && (
          <DeletedProjectList onRestored={() => toggle.current?.focus()} />
        )}
      </div>
    </div>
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
            lead: "Couldn't load deleted projects.",
            detail: workbenchErrorMessage(cause),
          });
      });
    const off = appEvents.on("projects-changed", ({ updated }) => {
      if (updated) setAttempt((n) => n + 1);
    });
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
        lead: `Couldn't restore “${project.name}”.`,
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
        <ReportIssueLink />
      </Notice>
    );
  if (!projects)
    return (
      <Skeleton label="Loading deleted projects…" lines={2} className="py-2" />
    );
  if (!projects.length)
    return <EmptyState compact title="No deleted projects." />;
  return (
    <ul>
      {projects.map((project) => (
        <li className="project-picker-row gap-3 py-3" key={project.id}>
          <div className="project-picker-info">
            <span className="project-picker-name">{project.name}</span>
            <span className="project-picker-subtitle">
              {[
                project.archivedAt &&
                  `Deleted ${dateLabel(project.archivedAt)}`,
                displayPath(project.root) ?? "No folder attached",
              ]
                .filter(Boolean)
                .join(" · ")}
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
