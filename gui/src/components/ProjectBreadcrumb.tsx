import { useEffect, useState } from "react";
import { router } from "../lib/router";
import { workspaceClient } from "../lib/workbench/workspaceClient";
import Button from "../ui/Button";
import "../ui/page.css";

/** Keeps project origin available when a result opens outside the project desk. */
export default function ProjectBreadcrumb({
  projectId,
}: {
  projectId: string;
}) {
  const [name, setName] = useState("Project");
  useEffect(() => {
    let live = true;
    setName("Project");
    void workspaceClient
      .getWorkspace(projectId)
      .then((project) => {
        if (live) setName(project.name);
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [projectId]);
  return (
    <nav className="ui-location max-w-[25rem]" aria-label="Location">
      <Button
        size="sm"
        variant="link"
        onClick={() =>
          void router.navigate({
            page: "workspace",
            projectId,
            surface: "project",
            destination: "overview",
          })
        }
      >
        <span className="truncate">{name}</span>
      </Button>
    </nav>
  );
}
