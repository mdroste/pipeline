/** Persist the setup identity before asking for a draft and its ID before
 * starting it. The coordinator uses the draft's ID for the schedule. After
 * an interruption only an explicit retry can start work. Never save the
 * layout captured when setup began or dismiss an open Customize panel. */
import { useEffect, useState, type Dispatch, type SetStateAction } from "react";
import { router } from "../../lib/router";
import { taskClient } from "../../lib/taskClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import { rankChain, reviewChain, weekly } from "./assistant";
import { readLayout, type Layout, type Tile } from "./layout";

type Pending = {
  operation: string;
  view: string;
  tile: string;
  session: string;
  /** Only New papers has search terms. */
  query: string;
  run?: string;
};
type Binding = { pending: Pending; layout: Layout; schedule: string };
type SetLayout = Dispatch<SetStateAction<Layout | null>>;

// The page can unmount and reopen while the native request is in flight.
const active = new Set<string>();
const listeners = new Set<(key: string, binding?: Binding) => void>();
function publish(key: string, binding?: Binding) {
  for (const listener of listeners) listener(key, binding);
}

function pending(key: string): Pending[] {
  const rows: Pending[] = JSON.parse(
    localStorage.getItem(key + ".setups") ?? "[]",
  );
  if (
    !Array.isArray(rows) ||
    !rows.every(
      (p) =>
        p &&
        [p.operation, p.view, p.tile, p.session, p.query].every(
          (value) => typeof value === "string",
        ) &&
        (p.run === undefined || typeof p.run === "string"),
    )
  )
    throw Error("Couldn't read unfinished Dashboard setups.");
  return rows;
}

function save(key: string, p: Pending, remove = false) {
  const rows = pending(key).filter((r) => r.operation !== p.operation);
  if (!remove) rows.push(p);
  if (rows.length) localStorage.setItem(key + ".setups", JSON.stringify(rows));
  else localStorage.removeItem(key + ".setups");
}

function target(layout: Layout, p: Pending) {
  const tile = layout.views
    .find((v) => v.id === p.view)
    ?.tiles.find((t) => t.id === p.tile);
  if (
    tile?.kind === (p.query ? "papers" : "review") &&
    (tile.query ?? "").trim() === p.query
  )
    return tile;
}

function link(layout: Layout, p: Pending, schedule: string) {
  const item = target(layout, p);
  if (!item || (item.automation && item.automation !== schedule)) return layout;
  return {
    ...layout,
    views: layout.views.map((v) =>
      v.id !== p.view
        ? v
        : {
            ...v,
            tiles: v.tiles.map((t) =>
              t.id === p.tile ? { ...t, automation: schedule } : t,
            ),
          },
    ),
  };
}

async function activate(key: string, p: Pending) {
  if (p.run && (await taskClient.schedules()).some((s) => s.id === p.run))
    return p.run;
  const run = await taskClient.prepare(
    p.query ? rankChain(p.query) : reviewChain(),
    p.session,
    {},
    p.query ? weekly(0, 8) : weekly(4, 16),
    p.operation,
    "continue",
  );
  if ((p.run && run.id !== p.run) || run.state !== "draft")
    throw Error(
      "Check the original schedule in Automations before trying again.",
    );
  // A failed local write here must leave the draft inactive.
  save(key, { ...p, run: run.id });
  const started = await taskClient.control(run, "start");
  return started.id;
}

async function finish(key: string, p: Pending) {
  if (active.has(p.operation)) throw Error("Setup is already in progress.");
  active.add(p.operation);
  try {
    const item = target(readLayout(key), p);
    if (!item || (item.automation && item.automation !== p.run))
      throw Error("The section changed. Check the schedule in Automations.");
    save(key, p);
    publish(key);
    const schedule = await activate(key, p);
    const current = readLayout(key);
    const layout = link(current, p, schedule);
    if (layout === current)
      throw Error(
        "The section changed. Manage the new schedule in Automations.",
      );
    localStorage.setItem(key, JSON.stringify(layout));
    publish(key, { pending: p, layout, schedule });
    save(key, p, true);
  } finally {
    active.delete(p.operation);
    publish(key);
  }
}

export function useWeeklySetup(
  key: string,
  setLayout: SetLayout,
  setDraft: SetLayout,
) {
  const [rows, setRows] = useState<Pending[]>([]);
  const [error, setError] = useState("");
  useEffect(() => {
    function update(storage: string, binding?: Binding) {
      if (storage !== key) return;
      if (binding) {
        setLayout(binding.layout);
        setDraft(
          (draft) => draft && link(draft, binding.pending, binding.schedule),
        );
      }
      try {
        setRows(pending(key));
      } catch (e) {
        setError(workbenchErrorMessage(e));
      }
    }
    listeners.add(update);
    update(key);
    return () => {
      listeners.delete(update);
    };
  }, [key, setLayout, setDraft]);

  async function start(view: string, item: Tile, session: string) {
    const existing = pending(key).find(
      (p) => p.view === view && p.tile === item.id,
    );
    const query = (item.query ?? "").trim();
    if (existing && (existing.session !== session || existing.query !== query))
      throw Error("Finish or dismiss the earlier setup first.");
    setError("");
    await finish(
      key,
      existing ?? {
        operation: "dashboard-" + crypto.randomUUID(),
        view,
        tile: item.id,
        session,
        query,
      },
    );
  }

  async function recover(p: Pending, dismiss = false) {
    setError("");
    try {
      if (dismiss) {
        save(key, p, true);
        publish(key);
      } else await finish(key, p);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    }
  }
  const recovery = (
    <>
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      {rows
        .filter((p) => !active.has(p.operation))
        .map((p) => (
          <Notice tone="warning" key={p.operation}>
            Setup is unfinished for{" "}
            {p.query ? "New papers (" + p.query + ")" : "Weekly review"}.
            {p.run &&
              " A schedule may already be active. Dismissing this notice leaves it running."}
            <div className="dash-tools">
              <Button size="sm" onClick={() => void recover(p)}>
                Resume setup
              </Button>
              <Button
                size="sm"
                onClick={() =>
                  void router.navigate({ page: "tasks", view: "scheduled" })
                }
              >
                Open Automations
              </Button>
              <Button
                size="sm"
                variant="quiet"
                onClick={() => void recover(p, true)}
              >
                Dismiss
              </Button>
            </div>
          </Notice>
        ))}
    </>
  );
  return { start, recovery };
}
