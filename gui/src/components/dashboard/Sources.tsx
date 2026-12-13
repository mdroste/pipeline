/** One manager for Settings and Dashboard. Saved URLs never populate inputs. */
import { useState } from "react";
import { useSettingsOperation } from "../settings/SaveState";
import AccountPicker from "./AccountPicker";
import SegmentedControl from "../../ui/SegmentedControl";
import Select from "../../ui/Select";
import { Icon } from "../../ui/icons";
import useProjectIndex from "../../hooks/useProjectIndex";
import { useFeeds, type Connections, type Feed, type Selection } from "./feeds";
import type { Project } from "./data";
import { date, primary, quiet, small } from "./Rows";
import "./dashboard.css";

type Props = { connections: Connections; projects: Project[] };

export function ConnectionSettings() {
  const { projects, error } = useProjectIndex();
  const connections = useFeeds(false);
  return (
    <>
      {error && (
        <p role="alert" className="dash-error">
          {error}
        </p>
      )}
      <Sources connections={connections} projects={projects} />
    </>
  );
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
  const picking = mode === "github" || mode === "google";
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
  ];
  const [disconnect, setDisconnect] = useState(false);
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
  return (
    <form
      className="dash-connect-form"
      onChange={() => setDirty(true)}
      onSubmit={async (e) => {
        e.preventDefault();
        if (disconnect || (picking && !selection)) return;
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
      {modes.length > 1 && (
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
      )}
      {picking && (
        <AccountPicker
          key={mode}
          github={github}
          feeds={connections.feeds}
          selection={selection}
          onChoose={choose}
        />
      )}
      {mode === "saved" && (
        <p className="dash-meta">
          {feed?.account} · {feed?.resource}
        </p>
      )}
      <div className="dash-connect-fields">
        {mode === "link" && (
          <label>
            {feed ? "Replace link" : "Source link"}
            <input
              className="ui-input"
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
          </label>
        )}
        <label>
          Display name
          <input
            className="ui-input"
            name="label"
            maxLength={80}
            autoComplete="off"
            defaultValue={feed?.label === feed?.resource ? "" : feed?.label}
            placeholder={feed?.resource ?? "Optional"}
          />
        </label>
        <div>
          Project
          <Select
            label="Link source to project"
            value={projectId}
            options={options}
            onChange={select}
          />
        </div>
        <div>
          Refresh while Dashboard is open
          <Select
            label="Refresh interval"
            value={minutes}
            options={["15", "30", "60"].map((value) => ({
              value,
              label: "Every " + value + " minutes",
            }))}
            onChange={interval}
          />
        </div>
      </div>
      <div className="dash-tools">
        <label>
          <input
            className="dash-check"
            name="remember"
            type="checkbox"
            defaultChecked={feed?.remember ?? true}
          />
          Remember on this computer
        </label>
        {!github && (
          <label>
            <input
              className="dash-check"
              name="busy"
              type="checkbox"
              defaultChecked={feed?.busy}
            />
            Busy only for calendars
          </label>
        )}
      </div>
      <p className="dash-meta">
        {mode === "link"
          ? "Use a Google Calendar or Trello .ics link, or a public GitHub repository URL. Keep private calendar links secret. "
          : ""}
        Pipeline encrypts saved links and credentials on this computer. Clear
        the Remember checkbox to connect only until you quit.
      </p>
      <div className="dash-tools">
        {disconnect && feed ? (
          <>
            <span>Remove this connection and its project links?</span>
            <button
              type="button"
              className={small}
              disabled={connections.saving}
              onClick={async () => {
                if (await connections.change({ action: "remove", id: feed.id }))
                  finish();
              }}
            >
              Confirm disconnect
            </button>
            <button
              type="button"
              className={quiet}
              onClick={() => setDisconnect(false)}
            >
              Keep connection
            </button>
          </>
        ) : (
          <>
            <button
              className={picking && !selection ? small : primary}
              disabled={connections.saving || (picking && !selection)}
            >
              {feed ? "Save changes" : "Connect"}
            </button>
            {!!connections.feeds.length && (
              <button type="button" className={quiet} onClick={finish}>
                Cancel
              </button>
            )}
            {feed && (
              <button
                type="button"
                className={quiet + " dash-disconnect"}
                onClick={() => setDisconnect(true)}
              >
                Disconnect
              </button>
            )}
          </>
        )}
      </div>
    </form>
  );
}

export default function Sources({
  connections,
  projects,
  close,
}: Props & { close?: () => void }) {
  const [editing, edit] = useState<string | null>(null);
  const { feeds, ready, error, saving } = connections;
  const finish = () => {
    connections.clearError();
    edit(null);
  };
  return (
    <section
      aria-label="Dashboard connections"
      className="dash-card dash-sources"
    >
      <div className="dash-tools">
        <h2>Calendars and issues</h2>
        {!!feeds.length && !editing && (
          <button className={small} onClick={() => edit("new")}>
            <Icon name="plus" />
            Add connection
          </button>
        )}
        {close && (
          <button
            className={quiet}
            onClick={() => {
              finish();
              close();
            }}
          >
            Done
          </button>
        )}
      </div>
      <p className="dash-meta">
        Connect Google Calendar or a Trello calendar to Schedule. Add GitHub
        issues from public or private repositories to Action items. Access is
        read-only across all Dashboard views in this research folder.
      </p>
      {!ready && !error && <span role="status">Loading connections…</span>}
      {error && (
        <div className="dash-tools">
          <span role="alert" className="dash-error">
            {error}
          </span>
          {!ready && (
            <button
              className={small}
              disabled={saving}
              onClick={() => void connections.change({ action: "list" })}
            >
              Try again
            </button>
          )}
        </div>
      )}
      {ready && (!feeds.length || editing === "new") && (
        <Editor connections={connections} projects={projects} finish={finish} />
      )}
      {feeds.map((f) => {
        const github = f.provider === "GitHub";
        const project =
          f.projectId === "all"
            ? "All projects"
            : (projects.find((p) => p.id === f.projectId)?.name ??
              "Unavailable project");
        return (
          <div className="dash-connection" key={f.id}>
            <div className="dash-tools">
              <span className="dash-symbol">
                <Icon name={github ? "code" : "clock"} />
              </span>
              <div className="dash-connection-info">
                <strong>{f.label}</strong>
                <span className="dash-meta">
                  {[
                    f.provider !== f.label && f.provider,
                    f.account,
                    f.private && "Private",
                    f.resource !== f.label && f.resource,
                    project,
                    f.busy && "Busy only",
                    f.remember ? "Saved" : "This session",
                    f.minutes + " min",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
                {f.updated && (
                  <span className="dash-meta">
                    Last refreshed {date(f.updated)} ·{" "}
                    {github
                      ? f.issues.length + " issues"
                      : f.events.length + " events in the next 60 days"}
                  </span>
                )}
              </div>
              <span
                className={
                  "dash-meta" +
                  (f.error
                    ? " dash-error"
                    : f.updated && !f.refreshing
                      ? " dash-connected"
                      : "")
                }
              >
                {f.refreshing
                  ? "Refreshing…"
                  : f.error
                    ? "Check connection"
                    : f.updated
                      ? "Connected"
                      : "Ready"}
              </span>
              <button
                className={quiet}
                disabled={f.refreshing || saving}
                aria-label={"Refresh " + f.label}
                onClick={() => connections.refresh(f)}
              >
                Refresh
              </button>
              <button
                className={small}
                disabled={saving || (editing !== null && editing !== f.id)}
                aria-expanded={editing === f.id}
                onClick={() => (editing === f.id ? finish() : edit(f.id))}
              >
                {editing === f.id ? "Close" : "Manage"}
              </button>
            </div>
            {f.error && (
              <span role="alert" className="dash-error">
                {f.error}
              </span>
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
    </section>
  );
}
