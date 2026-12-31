/** Connect a service that signs in with a pasted key or token: Todoist,
 * Trello or OpenAlex. The key and token go straight to the native side and
 * are never kept in the view; only the list of projects, boards or authors
 * to choose from comes back. */
import { useEffect, useRef, useState } from "react";
import Button from "../../ui/Button";
import ExternalLink from "../../ui/ExternalLink";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import {
  dashboardClient,
  type Catalog,
  type Login,
} from "../../lib/dashboardClient";
import type { Selection } from "./feeds";

export type TokenService = "todoist" | "trello" | "openalex";
const copy: Record<
  TokenService,
  { load: string; choose: string; help: string; link: string }
> = {
  todoist: {
    load: "Load projects",
    choose: "Todoist project",
    help: "Find your API token in Todoist under Settings → Integrations → Developer.",
    link: "https://app.todoist.com/app/settings/integrations/developer",
  },
  trello: {
    load: "Load boards",
    choose: "Trello board",
    help: "Create an API key in Trello’s Power-Up admin portal, then allow a read-only token for it.",
    link: "https://trello.com/power-ups/admin",
  },
  openalex: {
    load: "Find author",
    choose: "OpenAlex author",
    help: "Get a free API key from your OpenAlex account. Add your ORCID or name to follow citations of your work.",
    link: "https://openalex.org/settings/api",
  },
};

export default function TokenPicker({
  service,
  selection,
  onChoose,
}: {
  service: TokenService;
  selection?: Selection;
  onChoose: (choice?: Selection) => void;
}) {
  const key = useRef<HTMLInputElement>(null);
  const token = useRef<HTMLInputElement>(null);
  const author = useRef<HTMLInputElement>(null);
  const active = useRef<string | null>(null);
  const [catalog, setCatalog] = useState<Catalog>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  useEffect(
    () => () => {
      if (active.current)
        void dashboardClient.cancelSignIn(active.current).catch(() => {});
    },
    [],
  );
  async function load() {
    const value = (ref: { current: HTMLInputElement | null }) => {
      const text = ref.current?.value.trim() ?? "";
      if (ref.current && ref !== author) ref.current.value = "";
      return text;
    };
    const login: Login =
      service === "todoist"
        ? { method: "todoist", token: value(token) }
        : service === "trello"
          ? { method: "trello", key: value(key), token: value(token) }
          : { method: "openalex", key: value(key), author: value(author) };
    if (active.current)
      void dashboardClient.cancelSignIn(active.current).catch(() => {});
    const attempt = crypto.randomUUID();
    active.current = attempt;
    onChoose(undefined);
    setCatalog(undefined);
    setError("");
    setPending(true);
    try {
      const result = await dashboardClient.signIn(attempt, login, () => {});
      if (active.current === attempt) setCatalog(result);
    } catch (e) {
      if (active.current === attempt)
        setError(
          typeof e === "string"
            ? e
            : "Couldn’t connect. Check the key and try again.",
        );
    } finally {
      if (active.current === attempt) setPending(false);
    }
  }
  const text = copy[service];
  return (
    <div className="dash-login">
      {catalog ? (
        <div className="dash-connect-fields">
          <Select
            className="w-full"
            label={text.choose}
            value={selection ? String(selection.index) : ""}
            placeholder="Choose"
            options={catalog.resources.map((r, index) => ({
              value: String(index),
              label: r.name,
              badge: r.private ? "Private" : undefined,
            }))}
            onChange={(value) => {
              if (active.current)
                onChoose({ login: active.current, index: Number(value) });
            }}
          />
        </div>
      ) : (
        <>
          <p className="dash-meta">{text.help}</p>
          <div className="dash-connect-fields">
            {service !== "todoist" && (
              <TextField
                label="API key"
                ref={key}
                type="password"
                autoComplete="off"
                maxLength={128}
              />
            )}
            {service !== "openalex" && (
              <TextField
                label={service === "trello" ? "Token" : "API token"}
                ref={token}
                type="password"
                autoComplete="off"
                maxLength={512}
              />
            )}
            {service === "openalex" && (
              <TextField
                label="ORCID or name"
                ref={author}
                autoComplete="off"
                maxLength={200}
                placeholder="Optional"
              />
            )}
          </div>
          <div className="dash-tools">
            <Button
              size="sm"
              variant="primary"
              disabled={pending}
              onClick={() => void load()}
            >
              {text.load}
            </Button>
            <ExternalLink look="quiet" size="sm" url={text.link}>
              Get a key
            </ExternalLink>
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
