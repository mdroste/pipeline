import ProjectFolderAction from "./ProjectFolderAction";
import { preloadReviewSetup } from "./reviewPreload";
import type { AppPage, RecentProject } from "./NavRail";
import { Badge, Button } from "../ui";
import PageHeader from "../ui/PageHeader";
import { Icon, type IconName } from "../ui/icons";
import {
  pickUpTime,
  type PickUpEntry,
  type PickUpTarget,
} from "../lib/homePickUp";
import "./HomePage.css";

/** Projects shown under Recent projects; the Projects button lists them all. */
const RECENT_PROJECTS = 4;

function pickUpIcon(target: PickUpTarget): IconName {
  switch (target.kind) {
    case "run":
    case "batch":
      return "review";
    case "conversation":
      return "assistant";
    case "work":
      if (target.work.tab === "files") return "file";
      if (target.work.tab === "responses") return "notes";
      if (target.work.tab === "documents" || target.work.tab === "writing")
        return "manuscript";
      return "project";
  }
}

function RowTime({ at }: { at: string }) {
  return <time dateTime={at}>{pickUpTime(at)}</time>;
}

/** "Saturday, December 5" in the reader's locale. */
function Today() {
  const now = new Date();
  return (
    <time dateTime={now.toISOString().slice(0, 10)}>
      {now.toLocaleDateString(undefined, {
        weekday: "long",
        month: "long",
        day: "numeric",
      })}
    </time>
  );
}

export default function HomePage({
  projects,
  projectsLoading,
  projectsError,
  retryProjects,
  pickUp = [],
  onPickUp,
  onNewProject,
  onOpenFolder,
  onOpenProject,
  onNewReview,
  onNavigate,
  onSetUp,
  onExampleReview,
  onExampleProject,
}: {
  projects: RecentProject[];
  projectsLoading: boolean;
  projectsError?: boolean;
  retryProjects?: () => void;
  /** Live and unread reviews, recent conversations, and each project's last
   * opened item, live first and then newest first. */
  pickUp?: PickUpEntry[];
  onPickUp?: (entry: PickUpEntry) => void;
  onNewProject: () => void;
  onOpenFolder?: (id: string) => Promise<unknown>;
  onOpenProject: (projectId: string) => void;
  onNewReview: () => void;
  onNavigate: (page: AppPage) => void;
  /** Reopen the Get started guide. */
  onSetUp?: () => void;
  /** Open the bundled Example Review (no model call). */
  onExampleReview?: () => void;
  /** Open the disposable Projects walkthrough. */
  onExampleProject?: () => void;
}) {
  const actions = [
    {
      title: "Projects",
      description: "Open or start a project",
      icon: "project" as const,
      tone: "bg-blue-50 text-blue-700 dark:bg-blue-400/15 dark:text-blue-300",
      onClick: () => onNavigate("project-index"),
    },
    {
      title: "Review",
      description: "Feedback on a document",
      icon: "review" as const,
      tone: "bg-violet-50 text-violet-700 dark:bg-violet-400/15 dark:text-violet-300",
      tour: "new-review",
      onClick: onNewReview,
      preload: preloadReviewSetup,
    },
    {
      title: "Automate",
      description: "Sequences and schedules",
      icon: "tasks" as const,
      tone: "bg-success-soft text-success dark:bg-neutral-400/15 dark:text-neutral-300",
      onClick: () => onNavigate("tasks"),
    },
  ];
  // The walkthrough points at the first live review.
  const resumeTarget = pickUp.find(
    (entry) => entry.live && entry.target.kind === "run",
  );

  return (
    <div className="home-page min-h-full">
      <div className="ui-page ui-page--index">
        <div className="home-column">
          <PageHeader
            id="start-heading"
            title="What would you like to do?"
            context={<Today />}
          />
          <section aria-labelledby="start-heading" className="home-actions">
            {actions.map((action) => (
              <button
                key={action.title}
                type="button"
                onClick={action.onClick}
                onPointerEnter={action.preload}
                onFocus={action.preload}
                data-review-tour={action.tour}
                className="home-action"
              >
                <span className={`home-action-well ${action.tone}`}>
                  <Icon name={action.icon} className="home-action-icon" />
                </span>
                <span className="home-action-text">
                  <span className="home-action-title">{action.title}</span>{" "}
                  <span className="home-action-hint">{action.description}</span>
                </span>
                <Icon name="chevron-right" className="home-action-arrow" />
              </button>
            ))}
          </section>

          {pickUp.length > 0 && (
            <section aria-labelledby="pick-up-heading" className="home-section">
              <div className="home-label-row">
                <h2 id="pick-up-heading" className="home-label">
                  Pick up where you left off
                </h2>
              </div>
              <ul className="home-panel">
                {pickUp.map((entry) => (
                  <li key={entry.id}>
                    <button
                      type="button"
                      className="home-row"
                      onClick={() => onPickUp?.(entry)}
                      data-live={entry.live ?? undefined}
                      data-review-tour={
                        entry === resumeTarget ? "resume-review" : undefined
                      }
                    >
                      <span className="home-row-well">
                        <Icon
                          name={pickUpIcon(entry.target)}
                          className="home-row-icon"
                        />
                      </span>
                      <span className="home-row-name">
                        <span className="home-row-title" title={entry.title}>
                          {entry.title}
                        </span>{" "}
                        <span
                          className="home-row-detail"
                          data-tone={entry.warning ? "warning" : undefined}
                        >
                          {entry.detail}
                        </span>
                      </span>{" "}
                      <span className="home-row-meta">
                        {entry.live ? (
                          <Badge
                            kind={entry.live === "running" ? "running" : "idle"}
                            label={
                              entry.live === "running" ? "Running" : "Queued"
                            }
                            showLabel
                            className="home-pill"
                          />
                        ) : (
                          entry.at && <RowTime at={entry.at} />
                        )}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}

          <section aria-labelledby="projects-heading" className="home-section">
            <div className="home-label-row">
              <h2 id="projects-heading" className="home-label">
                Recent projects
              </h2>
              {onOpenFolder && (
                <ProjectFolderAction
                  onOpenProject={onOpenFolder}
                  refresh={retryProjects}
                />
              )}
              <Button
                size="sm"
                onClick={onNewProject}
                data-project-tour="new-project"
                className="home-button"
              >
                <Icon name="plus" className="home-button-icon" />
                New project
              </Button>
            </div>
            {projectsError && (
              <p role="alert">
                Couldn’t load recent projects.{" "}
                <button
                  className="ui-button"
                  disabled={projectsLoading}
                  onClick={retryProjects}
                >
                  Retry
                </button>
              </p>
            )}
            {projects.length > 0 ? (
              <ul className="home-panel">
                {projects.slice(0, RECENT_PROJECTS).map((project) => (
                  <li key={project.id}>
                    <button
                      type="button"
                      className="home-row"
                      onClick={() => onOpenProject(project.id)}
                    >
                      <span className="home-row-well">
                        <Icon name="project" className="home-row-icon" />
                      </span>
                      <span className="home-row-name">
                        <span className="home-row-title" title={project.name}>
                          {project.name}
                        </span>
                        {/* The folder itself is listed on Projects; Home only
                            flags a folder that has gone missing. */}
                        {project.missingRootAt && (
                          <>
                            {" "}
                            <span
                              className="home-row-detail"
                              data-tone="warning"
                            >
                              Folder unavailable
                            </span>
                          </>
                        )}
                      </span>{" "}
                      <span className="home-row-meta">
                        <RowTime at={project.updatedAt} />
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            ) : projectsError ? null : (
              <p className="home-empty">
                {projectsLoading
                  ? "Loading projects…"
                  : "No projects yet. A project keeps a paper's conversations, files, and research decisions together."}
              </p>
            )}
          </section>

          {(onSetUp || onExampleReview || onExampleProject) && (
            <div className="home-onboarding">
              <p className="home-onboarding-label">New to Pipeline?</p>
              <div className="home-onboarding-actions">
                {onSetUp && (
                  <Button size="sm" onClick={onSetUp} className="home-button">
                    <Icon name="settings" className="home-button-icon" />
                    Set up Pipeline
                  </Button>
                )}
                {onExampleReview && (
                  <Button
                    size="sm"
                    onClick={onExampleReview}
                    className="home-button"
                  >
                    <Icon name="review" className="home-button-icon" />
                    See an example review
                  </Button>
                )}
                {onExampleProject && (
                  <Button
                    size="sm"
                    onClick={onExampleProject}
                    className="home-button"
                  >
                    <Icon name="project" className="home-button-icon" />
                    Explore an example project
                  </Button>
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
