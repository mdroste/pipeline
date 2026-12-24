/** Dashboard source commands. Sign-in prompts travel on a channel scoped
 * to one attempt. Saved connections and credentials remain in Rust. */
import { Channel, invoke } from "@tauri-apps/api/core";

export type Prompt = { url: string; userCode?: string };
export type Catalog = {
  account: string;
  resources: { name: string; private: boolean }[];
};
export type Login =
  | { method: "google"; clientId: string; clientSecret: string }
  | { method: "github"; clientId: string }
  | { method: "token"; token: string }
  | { method: "todoist"; token: string }
  | { method: "trello"; key: string; token: string }
  | { method: "openalex"; key: string; author: string }
  | { method: "existing"; id: string };

type Preferences = {
  projectId: string;
  busy: boolean;
  label: string;
  minutes: number;
  remember: boolean;
};
export type Selection = { login: string; index: number };
export type Connection = Preferences & {
  account?: string | null;
  resource?: string | null;
  private?: boolean;
  id: string;
  provider:
    | "Google Calendar"
    | "Trello"
    | "GitHub"
    | "Todoist"
    | "Trello cards"
    | "OpenAlex";
  projects: Record<string, string>;
};
export type Change =
  | { action: "list" }
  | ({
      action: "save";
      id?: string;
      address?: string;
      selection?: Selection;
    } & Preferences)
  | { action: "assign"; id: string; series: string; projectId: string }
  | { action: "remove"; id: string };

/** A paper from arXiv or OpenAlex, with the few fields Dashboard shows. */
export type Work = {
  id: string;
  title: string;
  authors: string;
  venue: string;
  date: string;
  url: string | null;
  doi: string | null;
  /** Titles of the researcher's own works this one cites. */
  cites?: string[];
  source: "arXiv" | "OpenAlex";
};
export type Papers = {
  works: Work[];
  attribution: string | null;
  problems: string[];
};

/** The rows an account or GitHub source sent, already bounded in Rust. A
 * caller checks each field it reads. */
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function rowsOf(text: string): any[] {
  const rows: unknown = JSON.parse(text)?.rows;
  if (!Array.isArray(rows)) throw Error("Expected rows");
  return rows;
}

export const dashboardClient = {
  feed: (id: string) => invoke<string>("dashboard_feed", { id }),
  /** Which library the research data folder holds, or "" when it can't say. */
  library: () => invoke<string>("dashboard_library"),
  papers: (query: string) => invoke<Papers>("dashboard_papers", { query }),
  connections: (change: Change) =>
    invoke<Connection[]>("dashboard_connections", { change }),
  cancelSignIn: (attempt: string) =>
    invoke<void>("dashboard_cancel_sign_in", { attempt }),
  signIn(attempt: string, login: Login, onPrompt: (message: Prompt) => void) {
    const prompt = new Channel<Prompt>();
    prompt.onmessage = onPrompt;
    return invoke<Catalog>("dashboard_sign_in", { attempt, login, prompt });
  },
};
