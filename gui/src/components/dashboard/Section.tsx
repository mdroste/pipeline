/** One section's header and contents. The scope decides which projects a
 * section reads: its own pinned choice, or the view's projects. The header
 * names a pinned scope; following the view needs no label. */
import { open } from "@tauri-apps/plugin-shell";
import EmptyState from "../../ui/EmptyState";
import SectionHeading from "../../ui/SectionHeading";
import Skeleton from "../../ui/Skeleton";
import Tag from "../../ui/Tag";
import { notify } from "../DialogService";
import { isFiltered, modules, limitOf, type Board, type Tile } from "./layout";
import type { Project } from "./data";
import type { Planning } from "./plan";
import type { Connections } from "./feeds";
import { Row } from "./Rows";
import { Automations, Commits, Conversations, Projects } from "./Research";
import { Scope } from "./Customize";
import Actions from "./Actions";
import Usage from "./Usage";
import Schedule from "./Schedule";
import Capture from "./Capture";
import Code from "./Code";
import Deadlines from "./Deadlines";
import Pipeline from "./Pipeline";
import Writing from "./Writing";
import Reading from "./Reading";
import Tasks from "./Tasks";
import { Citations, NewPapers } from "./Papers";
import Weekly from "./Weekly";

export type SectionEnv = {
  board: Board;
  /** Every project, for scope pickers and names. */
  projects: Project[];
  loading: boolean;
  revision: number;
  autoRevision: number;
  accountRevision: number;
  refresh: () => void;
  planning: Planning;
  connections: Connections;
  onConversation: (id: string) => void;
  change: (id: string, patch: Partial<Tile>) => void;
  setup: (item: Tile, session: string) => Promise<void>;
  showSources: () => void;
  /** Opens Customize on a section's settings. */
  customize: (id: string) => void;
};

/** The projects a section reads, and the name of a scope it pins. */
export function scopeOf(item: Tile, board: Board, projects: Project[]) {
  const ids =
    item.scope === "follow"
      ? board.projects.length
        ? board.projects
        : ["all"]
      : [item.scope];
  const scoped = ids.includes("all")
    ? projects
    : projects.filter((p) => ids.includes(p.id));
  const pinned =
    item.scope === "follow"
      ? ""
      : item.scope === "all"
        ? "All projects"
        : item.scope === "unfiled"
          ? "Unfiled"
          : (scoped[0]?.name ?? "Unavailable project");
  return { ids, scoped, pinned };
}
/** The short label beside a section's name while arranging it. */
export function sectionTag(item: Tile, env: SectionEnv) {
  const { pinned } = scopeOf(item, env.board, env.projects);
  return [
    item.kind === "usage" ? "" : pinned,
    isFiltered(item) ? "Filtered" : "",
  ]
    .filter(Boolean)
    .join(" · ");
}

export function SectionHead({ item, env }: { item: Tile; env: SectionEnv }) {
  const { pinned } = scopeOf(item, env.board, env.projects);
  return (
    <div className="dash-cardhead">
      <SectionHeading level={2}>{modules[item.kind]}</SectionHeading>
      {item.kind === "chats" ? (
        <Scope
          item={item}
          board={env.board}
          projects={env.projects}
          loading={env.loading && !env.projects.length}
          size="sm"
          className="dash-scope"
          change={(patch) => env.change(item.id, patch)}
        />
      ) : (
        pinned && item.kind !== "usage" && <Tag>{pinned}</Tag>
      )}
    </div>
  );
}

export function SectionBody({ item, env }: { item: Tile; env: SectionEnv }) {
  const { ids, scoped } = scopeOf(item, env.board, env.projects);
  const props = {
    tile: item,
    projects: scoped,
    ids:
      ids.includes("all") || item.scope === "unfiled"
        ? ids
        : scoped.map((p) => p.id),
    revision: env.revision,
    autoRevision: env.autoRevision,
    refresh: env.refresh,
  };
  if (
    !ids.includes("all") &&
    item.scope !== "unfiled" &&
    !scoped.length &&
    item.kind !== "usage"
  )
    return env.loading ? (
      <Skeleton label="Loading projects…" lines={3} />
    ) : (
      <EmptyState compact title="Project unavailable." />
    );
  switch (item.kind) {
    case "chats":
      return (
        <Conversations
          {...props}
          all={env.projects}
          onConversation={env.onConversation}
        />
      );
    case "commits":
      return <Commits {...props} />;
    case "projects":
      return <Projects {...props} />;
    case "actions": {
      const feeds = env.connections.feeds.filter(
        (f) => ids.includes("all") || ids.includes(f.projectId),
      );
      return (
        <>
          <Actions {...props} planning={env.planning} />
          {feeds.flatMap((f) =>
            f.issues
              .slice(0, limitOf(item))
              .map((issue) => (
                <Row
                  key={issue.url}
                  title={issue.title}
                  meta={[
                    "GitHub",
                    f.label + " #" + issue.number,
                    scoped.find((p) => p.id === f.projectId)?.name,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                  onClick={() =>
                    void open(issue.url).catch(() =>
                      notify("Couldn’t open this issue.", "error"),
                    )
                  }
                />
              )),
          )}
        </>
      );
    }
    case "schedule":
      return (
        <Schedule
          {...props}
          planning={env.planning}
          connections={env.connections}
          onConversation={env.onConversation}
        />
      );
    case "usage":
      return (
        <Usage revision={env.revision} accountRevision={env.accountRevision} />
      );
    case "capture":
      return <Capture {...props} />;
    case "code":
      return <Code {...props} />;
    case "deadlines":
      return <Deadlines {...props} planning={env.planning} />;
    case "pipeline":
      return <Pipeline {...props} />;
    case "writing":
      return <Writing {...props} />;
    case "reading":
      return <Reading {...props} />;
    case "tasks":
      return (
        <Tasks
          {...props}
          connections={env.connections}
          showSources={env.showSources}
        />
      );
    case "citations":
      return (
        <Citations
          {...props}
          connections={env.connections}
          showSources={env.showSources}
        />
      );
    case "papers":
      return (
        <NewPapers
          {...props}
          setup={(session) => env.setup(item, session)}
          customize={() => env.customize(item.id)}
        />
      );
    case "review":
      return (
        <Weekly {...props} setup={(session) => env.setup(item, session)} />
      );
    case "attention":
    case "runs":
    case "discovery":
      return <Automations {...props} />;
    default:
      return null;
  }
}
