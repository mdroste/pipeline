// A Deslopify jump can be approximate. The reason belongs to this visit to
// the file, not to a saved tab, the file contents or the review's decisions.
import { useEffect, useState } from "react";
import useRouteSnapshot from "../../hooks/useRouteSnapshot";
import { appEvents } from "../../lib/appEvents";
import type { FileLocation } from "../../lib/fileLinks";
import { router, type AppRoute } from "../../lib/router";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";

type Source = NonNullable<
  Extract<AppRoute, { page: "workspace" }>["reportSource"]
>;

export default function ReviewSourceNote({
  workspaceId,
  active,
}: {
  workspaceId: string;
  active: FileLocation | null;
}) {
  const { route, revision } = useRouteSnapshot();
  if (
    route.page !== "workspace" ||
    route.projectId !== workspaceId ||
    !route.reportSource
  )
    return null;
  return (
    <LocationNote
      key={revision}
      source={route.reportSource}
      workspaceId={workspaceId}
      here={
        !!active && route.file === active.path && route.fileLine === active.line
      }
    />
  );
}

function LocationNote({
  source,
  here,
  workspaceId,
}: {
  source: Source;
  here: boolean;
  workspaceId: string;
}) {
  // The project's restored tabs can appear before the requested file opens.
  // Once the user leaves this passage, going back in Files must stay quiet.
  const [state, setState] = useState<"waiting" | "shown" | "left">("waiting");
  // Other project destinations hide Files while retaining the editor's draft.
  useEffect(
    () =>
      appEvents.on("workspace-destination", (next) => {
        if (next.workspaceId === workspaceId && next.tab !== "files")
          setState("left");
      }),
    [workspaceId],
  );
  if (state === "left") return null;
  if (!here) {
    if (state === "shown") setState("left");
    return null;
  }
  if (state === "waiting") setState("shown");
  const returnToReport = (choose = false) =>
    void router.navigate({
      page: "history",
      runId: source.runId,
      projectId: source.originProjectId,
      sourceEdit: { id: source.editId, choose },
    });
  return (
    <Notice
      className="file-pane-notice"
      role="status"
      onDismiss={() => setState("left")}
      dismissLabel="Dismiss location note"
      action={
        <>
          <Button size="sm" onClick={() => returnToReport()}>
            Back to report
          </Button>
          <Button
            size="sm"
            variant="quiet"
            onClick={() => returnToReport(true)}
          >
            Choose another source…
          </Button>
        </>
      }
    >
      {source.message}
    </Notice>
  );
}
