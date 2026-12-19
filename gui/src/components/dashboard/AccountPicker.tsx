/** OAuth stays native. Only the browser prompt and a temporary list of
 * choices enter the view. Cancel pending flows when leaving this editor. */
import Notice from "../../ui/Notice";
import { useEffect, useRef, useState } from "react";
import {
  dashboardClient,
  type Prompt,
  type Catalog,
  type Login,
} from "../../lib/dashboardClient";
import { open } from "@tauri-apps/plugin-shell";
import Select from "../../ui/Select";
import { primary, quiet, small } from "./Rows";
import type { Feed, Selection } from "./feeds";

function cancel(attempt: string | null) {
  if (attempt) void dashboardClient.cancelSignIn(attempt).catch(() => {});
}

export default function AccountPicker({
  github,
  feeds,
  onChoose,
  selection,
}: {
  github: boolean;
  feeds: Feed[];
  selection?: Selection;
  onChoose: (choice?: Selection) => void;
}) {
  const active = useRef<string | null>(null);
  const client = useRef<HTMLInputElement>(null);
  const secret = useRef<HTMLInputElement>(null);
  const [tokenMode, setTokenMode] = useState(false);
  const [prompt, setPrompt] = useState<Prompt>();
  const [pending, setPending] = useState(false);
  const [catalog, setCatalog] = useState<Catalog>();
  const [error, setError] = useState("");
  const [search, setSearch] = useState("");
  const provider = github ? "GitHub" : "Google Calendar";
  const accounts = new Map(
    feeds
      .filter((f) => f.provider === provider && f.account)
      .map((f) => [f.account, f.id]),
  );
  useEffect(
    () => () => {
      cancel(active.current);
      active.current = null;
    },
    [],
  );
  function reset() {
    cancel(active.current);
    active.current = null;
    onChoose(undefined);
    setPending(false);
    setPrompt(undefined);
    setCatalog(undefined);
    setError("");
    setSearch("");
  }
  function browse(url: string) {
    void open(url).catch(() =>
      setError("Couldn't open your browser. Choose Retry to try once more."),
    );
  }
  async function start(login: Login) {
    reset();
    const attempt = crypto.randomUUID();
    active.current = attempt;
    setPending(true);
    try {
      const result = await dashboardClient.signIn(attempt, login, (message) => {
        if (active.current !== attempt) return;
        setPrompt(message);
        browse(message.url);
      });
      if (active.current !== attempt) return;
      setCatalog(result);
      setError("");
    } catch (e) {
      if (active.current === attempt)
        setError(
          typeof e === "string"
            ? e
            : "Couldn't sign in. Choose Retry to try once more.",
        );
    } finally {
      if (active.current === attempt) {
        setPending(false);
        setPrompt(undefined);
      }
    }
  }
  function signIn() {
    const clientId = client.current?.value.trim() ?? "";
    const value = secret.current?.value.trim() ?? "";
    if (secret.current) secret.current.value = "";
    void start(
      tokenMode
        ? { method: "token", token: value }
        : github
          ? { method: "github", clientId }
          : { method: "google", clientId, clientSecret: value },
    );
  }
  const resource = github ? "repository" : "calendar";
  return (
    <div className="dash-login">
      {catalog ? (
        <>
          <div className="dash-tools">
            <strong>{catalog.account}</strong>
            <button type="button" className={quiet} onClick={reset}>
              Change account
            </button>
          </div>
          <div className="dash-connect-fields">
            {catalog.resources.length > 8 && (
              <input
                type="search"
                className="ui-input"
                aria-label={"Find a " + resource}
                placeholder={"Find a " + resource}
                value={search}
                onChange={(e) => setSearch(e.target.value)}
              />
            )}
            <Select
              label={github ? "Repository" : "Calendar"}
              value={selection ? String(selection.index) : ""}
              placeholder={"Choose a " + resource}
              options={catalog.resources
                .map((r, index) => ({
                  value: String(index),
                  label: r.name,
                  badge: r.private ? "Private" : undefined,
                }))
                .filter(
                  (r) =>
                    r.label
                      .toLowerCase()
                      .includes(search.trim().toLowerCase()) ||
                    r.value === String(selection?.index),
                )}
              onChange={(value) => {
                if (active.current)
                  onChoose({ login: active.current, index: Number(value) });
              }}
            />
          </div>
          {catalog.resources.length >= 500 && (
            <p className="dash-meta">
              Showing up to 500 results. Limit access to the sources you need.
            </p>
          )}
        </>
      ) : pending ? (
        <div className="dash-tools">
          <span role="status">
            {prompt
              ? prompt.userCode
                ? "Enter this code on GitHub"
                : "Finish signing in with Google in your browser."
              : "Looking up your account…"}
          </span>
          {prompt?.userCode && (
            <code className="dash-device-code">{prompt.userCode}</code>
          )}
          {prompt && (
            <button
              type="button"
              className={small}
              onClick={() => browse(prompt.url)}
            >
              Open browser
            </button>
          )}
          <button type="button" className={quiet} onClick={reset}>
            Cancel sign-in
          </button>
        </div>
      ) : (
        <>
          {!!accounts.size && (
            <div className="dash-tools">
              {Array.from(accounts, ([account, id]) => (
                <button
                  type="button"
                  key={id}
                  className={small}
                  onClick={() => void start({ method: "existing", id })}
                >
                  Use {account}
                </button>
              ))}
            </div>
          )}
          <p className="dash-meta">
            {tokenMode
              ? "Choose only the repositories you need and give Issues read-only access."
              : github
                ? "Use a GitHub App installed on your repositories with device flow enabled and read-only access to Issues."
                : "Use a Google Desktop app with the Calendar API enabled. Pipeline requests read access to your calendars and events."}
          </p>
          <div className="dash-connect-fields">
            {!tokenMode && (
              <label>
                {github ? "GitHub App client ID" : "Google Desktop client ID"}
                <input
                  ref={client}
                  autoComplete="off"
                  className="ui-input"
                  maxLength={256}
                  placeholder={
                    github ? "Client ID" : "…apps.googleusercontent.com"
                  }
                />
              </label>
            )}
            {(!github || tokenMode) && (
              <label>
                {tokenMode
                  ? "Fine-grained token"
                  : "Desktop client secret (if provided)"}
                <input
                  ref={secret}
                  className="ui-input"
                  type="password"
                  maxLength={tokenMode ? 8192 : 512}
                  autoComplete="off"
                  placeholder={tokenMode ? "github_pat_…" : "Client secret"}
                />
              </label>
            )}
          </div>
          <div className="dash-tools">
            <button type="button" className={primary} onClick={signIn}>
              {tokenMode
                ? "Load repositories"
                : github
                  ? "Sign in with GitHub"
                  : "Sign in with Google"}
            </button>
            {github && (
              <button
                type="button"
                className={small}
                onClick={() => {
                  reset();
                  setTokenMode(!tokenMode);
                }}
              >
                {tokenMode ? "Use browser sign-in" : "Use a fine-grained token"}
              </button>
            )}
            <button
              type="button"
              className={quiet}
              onClick={() =>
                browse(
                  tokenMode
                    ? "https://github.com/settings/personal-access-tokens/new?name=Pipeline+Dashboard&issues=read"
                    : github
                      ? "https://github.com/settings/apps"
                      : "https://console.cloud.google.com/auth/clients",
                )
              }
            >
              {tokenMode ? "Create token ↗" : "App settings ↗"}
            </button>
          </div>
        </>
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
    </div>
  );
}
