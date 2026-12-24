/** Reading queue: papers waiting in each project's reading inbox, with the
 * items added most recently to Zotero when the section is set to show a
 * library or collection. Marking a paper read or excluding it goes through
 * the inbox's own record of states. Zotero is read only, from the desktop
 * app on this computer, and keeps no read flag, so its items are simply the
 * newest. */
import { open } from "@tauri-apps/plugin-shell";
import { notify } from "../DialogService";
import { doiUrl } from "../../lib/issues";
import { projectIntegrations } from "../../lib/projectIntegrations";
import { relativeTime } from "../../lib/time";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { useSource } from "./data";
import { Action, List, project, Row, type Props } from "./Rows";
import { limitOf } from "./layout";

const link = (url: string) =>
  void open(url).catch(() => notify("Couldn't open this link."));

export default function Reading({ tile, projects, revision, refresh }: Props) {
  const ids = projects.map((p) => p.id).slice(0, 100);
  const limit = limitOf(tile);
  const inbox = useSource(
    "reading:" + JSON.stringify([ids, limit]),
    revision,
    () => projectIntegrations.readingQueue(ids, limit),
  );
  const zotero = useSource(
    "zotero:" + JSON.stringify([tile.zotero, limit]),
    revision,
    () =>
      tile.zotero === undefined
        ? Promise.resolve([])
        : projectIntegrations.zoteroRecent(tile.zotero || null, limit),
  );
  const name = (id: string) => projects.find((p) => p.id === id)?.name;
  async function mark(
    workspaceId: string,
    id: string,
    state: "read" | "excluded",
  ) {
    try {
      await projectIntegrations.readingState(workspaceId, id, state);
      refresh();
    } catch (e) {
      notify(workbenchErrorMessage(e));
    }
  }
  const rows = [
    ...(inbox.data ?? []).map((r) => ({
      at: r.retrievedAt ?? "",
      row: (
        <Row
          key={r.id}
          title={r.title}
          meta={[
            name(r.workspaceId),
            "Reading inbox",
            r.retrievedAt && relativeTime(r.retrievedAt),
          ]
            .filter(Boolean)
            .join(" · ")}
          onClick={() =>
            r.url ? link(r.url) : project(r.workspaceId, "documents")
          }
          extra={
            <>
              <Action
                label={"Mark read · " + r.title}
                icon="check"
                onClick={() => void mark(r.workspaceId, r.id, "read")}
              />
              <Action
                label={"Exclude · " + r.title}
                icon="close"
                onClick={() => void mark(r.workspaceId, r.id, "excluded")}
              />
            </>
          }
        />
      ),
    })),
    ...(zotero.data ?? []).map((z) => {
      const meta = [
        "Zotero",
        z.authors,
        z.year,
        z.added && "Added " + relativeTime(z.added),
      ]
        .filter(Boolean)
        .join(" · ");
      const target = z.doi ? doiUrl(z.doi) : z.url;
      return {
        at: z.added,
        row: target ? (
          <Row
            key={z.key}
            title={z.title}
            meta={meta}
            onClick={() => link(target)}
          />
        ) : (
          <div key={z.key} className="dash-row">
            <span className="dash-target">
              <span className="dash-copy">
                <strong>{z.title}</strong>
                <span>{meta}</span>
              </span>
            </span>
          </div>
        ),
      };
    }),
  ].sort((a, b) => b.at.localeCompare(a.at));
  return (
    <List
      pending={inbox.pending || zotero.pending}
      errors={[
        ...(inbox.error ? [{ id: "inbox", message: inbox.error }] : []),
        ...(zotero.error ? [{ id: "zotero", message: zotero.error }] : []),
      ]}
      projects={projects}
      limit={limit}
      empty="Nothing waiting to be read."
      rows={rows.map((r) => r.row)}
    />
  );
}
