// Detail panels share a single dialog. Only forms with local drafts need
// to survive closing; large paper and exhibit views render on demand.
import { useState, type ReactNode } from "react";
import { projectDate } from "../../../lib/projectIndex";
import type { LayoutProps, OverviewPanel } from "./useOverviewData";
import { CatchUpPane } from "../map/OverviewSince";
import OverviewPaper from "../map/OverviewPaper";
import OverviewExhibits from "../map/OverviewExhibits";
import OverviewChecks, { OverviewFolder } from "../map/OverviewChecks";
import OverviewTheory from "../map/OverviewTheory";
import OverviewResponses from "../map/OverviewResponses";
import OverviewDialog, { OverviewPane } from "../OverviewDialog";
import OverviewRows from "../OverviewRows";
import OverviewBrief from "../OverviewBrief";
import OverviewAttention from "../OverviewAttention";
import OverviewSources from "../OverviewSources";
import { ContextMenu, useContextMenu } from "../../../ui/ContextMenu";

import {
  AutomationFilesDialog,
  ConversationMenuItems,
} from "../../WorkspaceConversationActions";

export default function Panels({
  project: props,
  model,
  act,
  open: setPanel,
  panel,
  close,
  picker,
  noteTarget,
}: LayoutProps & {
  panel: OverviewPanel | null;
  close: () => void;
  picker: ReactNode;
  noteTarget: { id?: string; request: number };
}) {
  const { workspace, data, active = true, onAsk, onResume, setTab } = props;
  const {
    reading: { map },
    caught,
    since,
    showCatchUp,
    signals,
    reload,
    loading,
    attention,
    preferences,
    savePreferences,
    automationRows,
    derived,
    work,
    own,
  } = model;
  const acknowledge = () => {
    if (model.acknowledge()) close();
  };
  const detailBlock = [...derived, showCatchUp ? null : since].find(
    (block) => block?.id === panel,
  );
  const sessionMenu = useContextMenu<(typeof own)[number]>();
  const menuSession = sessionMenu.target;
  const [filesFor, setFilesFor] = useState<string | null>(null);
  const navigateTab = (tab: Parameters<typeof setTab>[0]) => {
    close();
    setTab(tab);
  };
  return (
    <OverviewDialog
      onClose={close}
      error={props.error}
      onDismissError={props.onDismissError}
      busy={props.busy}
      open={active && panel !== null}
      title={
        panel === "draft"
          ? "Builds & reviews"
          : (detailBlock?.title ??
            {
              brief: "Project context",
              notes: "Project context",
              options: "Project options",
              add: "Add to project",
              conversation: "Recent work",
              needs: "Attention",
              since: caught?.title ?? "Recent changes",
              outline: "Paper outline",
              figures: "Tables & figures",
              theory: "Theory",
              responses: "Responses",
              folder: "Folder overview",
              checks: "Checks",
              repository: "Repository",
            }[panel ?? "needs"] ??
            "Attention")
      }
    >
      {panel === "outline" && map?.paper && (
        <OverviewPaper map={map} changes={caught?.sections} onAction={act} />
      )}
      {panel === "figures" && map && (
        <OverviewExhibits map={map} onAction={act} />
      )}
      {panel === "theory" && (
        <OverviewTheory rows={model.theory} onAction={act} />
      )}
      {panel === "responses" && model.coverage && (
        <OverviewResponses coverage={model.coverage} onAction={act} />
      )}
      {panel === "checks" && (
        <OverviewChecks
          checks={model.reading.checks}
          loading={model.reading.loading}
          onAction={act}
        />
      )}
      {panel === "folder" && map && (
        <OverviewFolder
          map={map}
          onAction={act}
          onReload={model.reading.reload}
        />
      )}
      <OverviewPane open={active && (panel === "brief" || panel === "notes")}>
        <OverviewBrief
          {...props}
          selectedNoteId={noteTarget.id}
          selectedNoteRequest={noteTarget.request}
          onAsk={(prompt, context) => {
            close();
            onAsk(prompt, context);
          }}
        />
      </OverviewPane>
      <OverviewPane open={active && panel === "options"}>
        {props.options?.(close, active && panel === "options", picker) ?? (
          <>
            {picker}
            <button
              type="button"
              className="ui-button"
              onClick={() => navigateTab("project-settings")}
            >
              Project settings
            </button>
          </>
        )}
      </OverviewPane>
      <OverviewPane open={active && panel === "needs"}>
        {data.tasksCursor && (
          <p className="overview-meta">
            More action items may be available in All action items.
          </p>
        )}
        <OverviewAttention
          rows={attention}
          preferences={preferences}
          onPreferences={savePreferences}
          onAction={act}
        />
        <button
          type="button"
          className="ui-button"
          onClick={() => navigateTab("tasks")}
        >
          All action items
        </button>
      </OverviewPane>
      <OverviewPane open={active && panel === "add"}>
        <div className="overview-tool-grid">
          <button
            type="button"
            className="ui-button"
            onClick={() => {
              close();
              props.onImportPaper(false);
            }}
          >
            Add document
          </button>
          <button
            type="button"
            className="ui-button"
            onClick={() => {
              close();
              props.onImportPaper(true);
            }}
          >
            Import LaTeX folder
          </button>
          <button
            type="button"
            className="ui-button"
            onClick={() => {
              close();
              workspace?.root ? setTab("files") : props.onAttachFolder();
            }}
          >
            {workspace?.root ? "Open files" : "Attach folder"}
          </button>
          <button
            type="button"
            className="ui-button"
            onClick={() => setPanel("notes")}
          >
            Add a note
          </button>
          <button
            type="button"
            className="ui-button"
            onClick={() => navigateTab("tasks")}
          >
            Add an action item
          </button>
        </div>
      </OverviewPane>
      {detailBlock && (
        <>
          <OverviewRows
            key={detailBlock.id}
            block={detailBlock}
            busy={loading}
            onAction={act}
            pageSize={6}
          />
          {panel === "since" && (
            <button
              type="button"
              className="ui-button"
              disabled={loading}
              onClick={acknowledge}
            >
              Mark these changes seen
            </button>
          )}
          {panel === "repository" && (
            <button
              type="button"
              className="ui-button"
              onClick={() => navigateTab("version-control")}
            >
              Version control
            </button>
          )}
        </>
      )}
      <OverviewPane open={active && showCatchUp && panel === "since"}>
        {caught && (
          <CatchUpPane
            catchUp={caught}
            busy={loading}
            onAction={act}
            onSeen={acknowledge}
          />
        )}
        {since && automationRows?.length ? (
          <OverviewRows
            block={{ ...since, title: "Automations", rows: automationRows }}
            onAction={act}
            pageSize={3}
          />
        ) : null}
      </OverviewPane>
      <OverviewPane open={active && panel === "draft"}>
        <OverviewSources
          signals={signals}
          onRefresh={reload}
          tasksPartial={Boolean(data.tasksCursor)}
        />
      </OverviewPane>
      <OverviewPane open={active && panel === "conversation"}>
        {work.map((item) => (
          <div className="overview-conversation" key={item.id}>
            <span>
              {item.title}
              <small>{projectDate(item.at)}</small>
            </span>
            <button
              type="button"
              className="project-home-link"
              onClick={() => {
                close();
                props.onOpenWork?.(item);
              }}
            >
              Continue →
            </button>
          </div>
        ))}
        {own.map((session) => (
          <div
            className="overview-conversation"
            key={session.id}
            onContextMenu={sessionMenu.onContextMenu(session)}
          >
            <span>
              {session.title}
              <small>{projectDate(session.updatedAt)}</small>
            </span>
            <button
              type="button"
              className="project-home-link"
              onClick={() => {
                close();
                onResume(session.id);
              }}
            >
              Resume conversation →
            </button>
          </div>
        ))}
        {menuSession && (
          <ContextMenu
            menu={sessionMenu}
            label={`Actions for ${menuSession.title}`}
          >
            <ConversationMenuItems
              session={menuSession}
              onOpen={() => {
                close();
                onResume(menuSession.id);
              }}
              onShowAutomationFiles={() => setFilesFor(menuSession.id)}
            />
          </ContextMenu>
        )}
        {filesFor && (
          <AutomationFilesDialog
            sessionId={filesFor}
            onClose={() => setFilesFor(null)}
          />
        )}
      </OverviewPane>
    </OverviewDialog>
  );
}
