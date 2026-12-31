/** One manager for Settings and Dashboard. Saved URLs never populate inputs.
 * Settings → Dashboard sources draws it as a Settings card; Dashboard draws it
 * as one of its own cards. */
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Field from "../../ui/Field";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Tag from "../../ui/Tag";
import TextField from "../../ui/TextField";
import { useState, type ReactNode } from "react";
import { confirmDialog } from "../DialogService";
import { useSettingsOperation } from "../settings/SaveState";
import { SectionHeader, SettingsCard } from "../settings/controls";
import ConnectionPill from "../settings/ConnectionPill";
import AccountPicker from "./AccountPicker";
import TokenPicker, { type TokenService } from "./TokenPicker";
import SegmentedControl from "../../ui/SegmentedControl";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import { Icon } from "../../ui/icons";
import useProjectIndex from "../../hooks/useProjectIndex";
import { plural } from "../../lib/format";
import { useFeeds, type Connections, type Feed, type Selection } from "./feeds";
import type { Project } from "./data";
import { date } from "./Rows";
import "./dashboard.css";

type Props = { connections: Connections; projects: Project[] };

export function ConnectionSettings() {
  const { projects, error } = useProjectIndex();
  const connections = useFeeds(false);
  return (
    <>
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      <Sources
        connections={connections}
        projects={projects}
        variant="settings"
      />
    </>
  );
}

/** What an existing source holds, for its editor. */
function facts(feed: Feed) {
  return [
    feed.resource !== feed.label && feed.resource,
    feed.private && "Private",
    feed.updated && "Last refreshed " + date(feed.updated),
    feed.updated &&
      (feed.provider === "GitHub"
        ? plural(feed.issues.length, "issue")
        : feed.provider === "Todoist" || feed.provider === "Trello cards"
          ? plural(feed.tasks.length, "open item")
          : feed.provider === "OpenAlex"
            ? plural(feed.works.length, "citing work")
            : plural(feed.events.length, "event") + " in the next 60 days"),
  ]
    .filter(Boolean)
    .join(" · ");
}

function Editor({
  connections,
  projects,
  feed,
  finish,
}: Props & {
  feed?: Feed;
  finish: () => void;
}) {
  const [projectId, select] = useState(feed?.projectId ?? "all");
  const [minutes, interval] = useState(String(feed?.minutes ?? 15));
  const [selection, choose] = useState<Selection>();
  const [mode, setMode] = useState(feed?.account ? "saved" : "link");
  const token = (["todoist", "trello", "openalex"] as const).find(
    (m) => m === mode,
  ) as TokenService | undefined;
  const picking = mode === "github" || mode === "google" || !!token;
  const tokenFeed = ["Todoist", "Trello cards", "OpenAlex"].includes(
    feed?.provider ?? "",
  );
  const calendar = !token && !(mode === "saved" && tokenFeed);
  const [linkGithub, setGithub] = useState(feed?.provider === "GitHub");
  const github =
    mode === "github" ||
    (mode === "saved" && feed?.provider === "GitHub") ||
    (mode === "link" && linkGithub);
  const modes = [
    feed?.account
      ? { value: "saved", label: "Current account" }
      : { value: "link", label: "Paste a link" },
    ...(!feed || feed.provider === "GitHub"
      ? [
          {
            value: "github",
            label: feed?.account ? "Reconnect GitHub" : "GitHub",
          },
        ]
      : []),
    ...(!feed || feed.provider === "Google Calendar"
      ? [
          {
            value: "google",
            label: feed?.account ? "Reconnect Google" : "Google Calendar",
          },
        ]
      : []),
    ...(
      [
        ["todoist", "Todoist", "Todoist"],
        ["trello", "Trello cards", "Trello board"],
        ["openalex", "OpenAlex", "OpenAlex"],
      ] as const
    )
      .filter(([, provider]) => !feed || feed.provider === provider)
      .map(([value, , label]) => ({
        value,
        label: feed?.account ? "Reconnect " + label : label,
      })),
  ];
  const [dirty, setDirty] = useState(false);
  useSettingsOperation({
    dirty:
      dirty ||
      picking ||
      projectId !== (feed?.projectId ?? "all") ||
      Number(minutes) !== (feed?.minutes ?? 15),
    pending: connections.saving,
  });
  const options = [
    { label: "All projects", value: "all" },
    ...projects.map((p) => ({ label: p.name, value: p.id })),
  ];
  if (!options.some((o) => o.value === projectId))
    options.push({ label: "Unavailable project", value: projectId });
  async function disconnect(source: Feed) {
    if (
      (await confirmDialog(
        "This removes the connection and its links to projects.",
        {
          title: `Disconnect “${source.label}”?`,
          confirmLabel: "Disconnect source",
          destructive: true,
        },
      )) &&
      (await connections.change({ action: "remove", id: source.id }))
    )
      finish();
  }
  return (
    <form
      className="dash-connect-form"
      onChange={() => setDirty(true)}
      onSubmit={async (e) => {
        e.preventDefault();
        if (picking && !selection) return;
        const form = new FormData(e.currentTarget);
        const address = String(form.get("address") ?? "").trim();
        if (
          await connections.change({
            action: "save",
            id: feed?.id,
            address: address || undefined,
            selection,
            projectId,
            label: String(form.get("label") ?? "").trim(),
            busy: form.has("busy"),
            remember: form.has("remember"),
            minutes: Number(minutes),
          })
        )
          finish();
      }}
    >
      {feed && facts(feed) && <p className="dash-meta">{facts(feed)}</p>}
      {modes.length > 4 ? (
        <div className="dash-connect-fields">
          <Select
            className="w-full"
            label="Connection method"
            options={modes}
            value={mode}
            onChange={(v) => {
              choose(undefined);
              setMode(v);
            }}
          />
        </div>
      ) : (
        modes.length > 1 && (
          <div className="dash-tools">
            <SegmentedControl
              label="Connection method"
              options={modes}
              value={mode}
              onChange={(v) => {
                choose(undefined);
                setMode(v);
              }}
            />
          </div>
        )
      )}
      {token && (
        <TokenPicker
          key={mode}
          service={token}
          selection={selection}
          onChoose={choose}
        />
      )}
      {picking && !token && (
        <AccountPicker
          key={mode}
          github={github}
          feeds={connections.feeds}
          selection={selection}
          onChoose={choose}
        />
      )}
      <div className="dash-connect-fields">
        {mode === "link" && (
          <TextField
            label={feed ? "Replace link" : "Source link"}
            help="Use an .ics calendar link or a public GitHub repository URL."
            type="password"
            name="address"
            autoComplete="off"
            required={!feed}
            maxLength={4096}
            onChange={(e) => {
              if (!feed)
                setGithub(
                  /^https:\/\/github\.com\//i.test(e.target.value.trim()),
                );
            }}
            placeholder={
              feed ? "Leave blank to keep the current link" : "https://…"
            }
          />
        )}
        <TextField
          label="Display name"
          name="label"
          maxLength={80}
          autoComplete="off"
          defaultValue={feed?.label === feed?.resource ? "" : feed?.label}
          placeholder={feed?.resource ?? "Optional"}
        />
        <Field label="Project">
          {(field) => (
            <Select
              className="w-full"
              id={field.id}
              label="Link source to project"
              value={projectId}
              options={options}
              onChange={select}
            />
          )}
        </Field>
        <Field label="Refresh while Dashboard is open">
          {(field) => (
            <Select
              className="w-full"
              id={field.id}
              label="Refresh interval"
              value={minutes}
              options={["15", "30", "60"].map((value) => ({
                value,
                label: "Every " + value + " minutes",
              }))}
              onChange={interval}
            />
          )}
        </Field>
      </div>
      <div className="flex flex-wrap items-center gap-x-5 gap-y-2">
        <Checkbox
          name="remember"
          defaultChecked={feed?.remember ?? true}
          label="Remember on this computer"
        />
        {!github && calendar && (
          <Checkbox
            name="busy"
            defaultChecked={feed?.busy}
            label="Busy only for calendars"
          />
        )}
      </div>
      <div className="dash-tools">
        <Button
          size="sm"
          variant={picking && !selection ? "default" : "primary"}
          type="submit"
          disabled={connections.saving || (picking && !selection)}
        >
          {feed ? "Save changes" : "Connect"}
        </Button>
        {!!connections.feeds.length && (
          <Button size="sm" variant="quiet" onClick={finish}>
            Cancel
          </Button>
        )}
        {feed && (
          <Button
            size="sm"
            variant="quiet"
            className="ml-auto text-danger"
            disabled={connections.saving}
            onClick={() => void disconnect(feed)}
          >
            Disconnect
          </Button>
        )}
      </div>
    </form>
  );
}

export default function Sources({
  connections,
  projects,
  close,
  variant = "dashboard",
}: Props & { close?: () => void; variant?: "dashboard" | "settings" }) {
  const [editing, edit] = useState<string | null>(null);
  const { feeds, ready, error, saving } = connections;
  const finish = () => {
    connections.clearError();
    edit(null);
  };
  const add = !!feeds.length && !editing && (
    <Button size="sm" onClick={() => edit("new")}>
      <Icon name="plus" />
      Add source
    </Button>
  );
  const frame = (body: ReactNode) =>
    variant === "settings" ? (
      <SettingsCard id="dashboard-sources">
        <div className="settings-provider-header">
          <div className="min-w-0 flex-1">
            <SectionHeader
              title="Sources"
              description="Read-only connections for Dashboard sections."
            />
          </div>
          {add}
        </div>
        <div className="dash-sources">{body}</div>
      </SettingsCard>
    ) : (
      <section
        aria-label="Dashboard sources"
        className="dash-card dash-sources"
      >
        <div className="dash-tools">
          <SectionHeading level={2} className="mr-auto">
            Sources
          </SectionHeading>
          {add}
          {close && (
            <Button
              size="sm"
              variant="quiet"
              onClick={() => {
                finish();
                close();
              }}
            >
              Done
            </Button>
          )}
        </div>
        {body}
      </section>
    );
  return frame(
    <>
      {!ready && !error && <Spinner inline label="Loading sources…" />}
      {error && (
        <Notice
          tone="error"
          role="alert"
          action={
            !ready && (
              <Button
                size="sm"
                disabled={saving}
                onClick={() => void connections.change({ action: "list" })}
              >
                Retry
              </Button>
            )
          }
        >
          {error}
        </Notice>
      )}
      {ready && (!feeds.length || editing === "new") && (
        <Editor connections={connections} projects={projects} finish={finish} />
      )}
      {feeds.map((f) => {
        const project =
          f.projectId === "all"
            ? "All projects"
            : (projects.find((p) => p.id === f.projectId)?.name ??
              "Unavailable project");
        return (
          <div className="dash-connection" key={f.id}>
            <div className="dash-tools">
              <div className="dash-connection-info">
                <strong>{f.label}</strong>
                <span className="dash-meta">
                  {[f.provider !== f.label && f.provider, f.account, project]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
                {f.updated && f.more && (
                  <Tag tone="attention" className="justify-self-start">
                    Incomplete list
                  </Tag>
                )}
              </div>
              <ConnectionPill
                state={
                  f.refreshing
                    ? "checking"
                    : f.error
                      ? "problem"
                      : f.updated
                        ? "connected"
                        : "not-checked"
                }
              />
              <Button
                size="sm"
                variant="quiet"
                disabled={f.refreshing || saving}
                aria-label={"Refresh " + f.label}
                onClick={() => connections.refresh(f)}
              >
                Refresh
              </Button>
              <Button
                size="sm"
                disabled={saving || (editing !== null && editing !== f.id)}
                aria-expanded={editing === f.id}
                onClick={() => (editing === f.id ? finish() : edit(f.id))}
              >
                {editing === f.id ? "Close" : "Manage"}
              </Button>
            </div>
            {f.error && (
              <Notice tone="error" role="alert">
                {f.error}
              </Notice>
            )}
            {editing === f.id && (
              <Editor
                connections={connections}
                projects={projects}
                feed={f}
                finish={finish}
              />
            )}
          </div>
        );
      })}
    </>,
  );
}
