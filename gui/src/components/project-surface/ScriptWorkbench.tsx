import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  scriptClient,
  type ScriptBlock,
  type Interpreter,
  type ScriptResult,
} from "../../lib/scriptClient";
import { dateTimeLabel } from "../../lib/time";
import { executionClient } from "../../lib/workbench/executionClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import Tooltip from "../../ui/Tooltip";
import { notify } from "../DialogService";
import OverviewDialog from "./OverviewDialog";
import Figures, { type Figure } from "./Figures";
import { IssueLinks } from "./RunInspection";
import { diagnostics, ScriptContext, type Issue } from "./scriptContext";

type Entry = ScriptBlock &
  ScriptResult & { id: string; label: string; issues: Issue[] };
const languageOf = (path: string) => (/\.py$/i.test(path) ? "python" : "stata");
const languageName = (language: string) =>
  language === "python" ? "Python" : language === "stata" ? "Stata" : language;
function entryPlots(entry: Entry): Figure[] {
  return entry.plots.map((data, i) => ({
    name: "plot-" + (i + 1) + ".png",
    label: entry.label + " · " + (i + 1),
    id: entry.id + "/" + i,
    load: async () => data,
    note: entry.success
      ? undefined
      : "This command failed. Its figures may be incomplete.",
  }));
}

export default function ScriptWorkbench({
  workspaceId,
  visible = true,
  paths,
  root,
  children,
  onRun,
  showProfile,
}: {
  workspaceId: string;
  visible?: boolean;
  paths: string[];
  root?: string | null;
  children: ReactNode;
  onRun: () => void;
  showProfile: boolean;
}) {
  const [session, setSession] = useState<Interpreter | null>(null);
  const [pending, setPending] = useState<{
    block: ScriptBlock;
    clean: boolean;
    currentId?: string;
    restart?: boolean;
  }>();
  const [busy, setBusy] = useState(false);
  const [stopping, setStopping] = useState(false);
  const [python, setPython] = useState("");
  const [tools, setTools] = useState<string[]>([]);
  const [automatic, setAutomatic] = useState<string | null>(null);
  const [history, setHistory] = useState<Entry[]>([]);
  const [selected, setSelected] = useState("");
  const [error, setError] = useState("");
  const [open, setOpen] = useState(false);
  const [issues, report] = useState<{ path: string; items: Issue[] } | null>(
    null,
  );
  const active = useRef(false);
  const approved = useRef<string | null>(null);
  const continuing =
    pending &&
    !pending.clean &&
    !pending.restart &&
    session &&
    session.language === languageOf(pending.block.path);
  const entry = history.find((e) => e.id === selected);
  const live = busy || !!session?.busy;
  useEffect(() => {
    if (!visible && !busy) return;
    let mounted = true;
    let pending = false;
    const check = () => {
      if (pending || document.visibilityState === "hidden") return;
      pending = true;
      void scriptClient
        .status(workspaceId)
        .then((s) => {
          if (mounted) setSession(s);
        })
        .catch(() => undefined)
        .finally(() => {
          pending = false;
        });
    };
    check();
    const timer = setInterval(check, busy ? 500 : 3000);
    return () => {
      mounted = false;
      clearInterval(timer);
    };
  }, [workspaceId, busy, visible]);
  useEffect(() => {
    if (!pending || languageOf(pending.block.path) !== "python" || continuing)
      return;
    let mounted = true;
    void scriptClient.automaticPython().then((path) => {
      if (mounted) setAutomatic(path);
    });
    void executionClient
      .detectToolchains(workspaceId)
      .then((report) => {
        if (!mounted) return;
        const options = [
          ...report.tools.filter((t) => t.kind === "python").map((t) => t.path),
          ...(report.project?.pythonEnvironments ?? []).flatMap((e) =>
            e.interpreter ? [e.interpreter] : [],
          ),
        ];
        setTools([...new Set(options)]);
      })
      .catch(() => undefined);
    return () => {
      mounted = false;
    };
  }, [pending, workspaceId, session?.id]);
  useEffect(() => {
    if (showProfile) setOpen(false);
  }, [showProfile]);
  const stop = async () => {
    setStopping(true);
    try {
      const current = session ?? (await scriptClient.status(workspaceId));
      if (current) await scriptClient.stop(workspaceId, current.id);
      // Python keeps its session when only the command was stopped.
      setSession(await scriptClient.status(workspaceId));
    } finally {
      setStopping(false);
    }
  };
  const execute = async (block: ScriptBlock, clean: boolean, reset = false) => {
    if (active.current || live || stopping) return;
    active.current = true;
    setBusy(true);
    setPending(undefined);
    setOpen(true);
    setError("");
    report(null);
    onRun();
    try {
      const restart =
        reset || clean || session?.language !== languageOf(block.path);
      if (session && restart) await stop();
      const result = await scriptClient.submit({
        ...block,
        workspaceId,
        sessionId: restart ? null : (session?.id ?? null),
        persistent: !clean,
        python: python.trim() || null,
      });
      const id = crypto.randomUUID();
      const label =
        block.path +
        " · line " +
        block.line +
        " · " +
        dateTimeLabel(new Date());
      const items = diagnostics(block.path, root ?? "", result.output, block);
      const next = { ...block, ...result, id, label, issues: items };
      setHistory((old) => {
        let total = 0;
        return [next, ...old].slice(0, 12).filter((row) => {
          total +=
            row.plots.reduce((sum, p) => sum + p.length, 0) +
            row.output.length +
            row.code.length;
          return total <= 48 * 1024 * 1024;
        });
      });
      report({ path: block.path, items });
      setSelected(id);
      approved.current = result.session?.id ?? null;
      setSession(result.session);
    } catch (e) {
      setError("Couldn't run the command. " + workbenchErrorMessage(e));
      setSelected("");
    } finally {
      active.current = false;
      setBusy(false);
    }
  };
  // The results bar appears once a command has run here. A session left
  // running from earlier shows nothing until then.
  const ran = live || history.length > 0 || Boolean(error);
  const stopSession = () =>
    void stop().catch((e) =>
      notify("Couldn't stop the session. " + workbenchErrorMessage(e)),
    );
  const request = (block: ScriptBlock, clean: boolean) => {
    if (!block.code.trim()) {
      notify("Select code or place the cursor on a statement.", "info");
      return;
    }
    if (
      !clean &&
      session?.language === languageOf(block.path) &&
      session.id === approved.current &&
      !session.stopping
    )
      void execute(block, false);
    else setPending({ block, clean, currentId: session?.id });
  };
  return (
    <ScriptContext.Provider
      value={{
        workspaceId,
        paths,
        busy: live || stopping,
        beforeProfile: () => {
          if (!live && !stopping) return true;
          notify(
            "Wait for the current command to finish or stop it, then run the script again.",
            "info",
          );
          return false;
        },
        request,
        issues,
        report,
      }}
    >
      {children}
      {ran && (
        <section
          aria-label="Interactive results"
          className="flex max-h-[45%] shrink-0 flex-col overflow-hidden border-t border-line bg-surface text-xs"
        >
          <div className="file-toolbar">
            <button
              aria-expanded={open}
              onClick={() => {
                if (!open) onRun();
                setOpen(!open);
              }}
            >
              {open ? "Hide results" : "Show results"}
            </button>
            <strong>
              {session ? languageName(session.language) + " · " : ""}
              {stopping || session?.stopping
                ? "Stopping…"
                : live
                  ? "Running…"
                  : session
                    ? "Variables kept from the last run"
                    : "Session ended"}
            </strong>
            {session && !live && entry && (
              <Tooltip label="Review the selected command, then run it again in a new session">
                <button
                  type="button"
                  disabled={stopping}
                  onClick={() =>
                    setPending({
                      block: {
                        code: entry.code,
                        path: entry.path,
                        line: entry.line,
                      },
                      clean: false,
                      currentId: session.id,
                      restart: true,
                    })
                  }
                >
                  Restart and rerun…
                </button>
              </Tooltip>
            )}
            {live ? (
              <Tooltip
                label={
                  session?.language === "python"
                    ? "Stop this command and keep the session’s variables. If Python doesn’t respond, the session ends."
                    : "Stata can’t stop a command and keep its data. This ends the session and discards the data."
                }
              >
                <button disabled={stopping || !session} onClick={stopSession}>
                  {session?.language === "stata" ? "Stop session" : "Stop"}
                </button>
              </Tooltip>
            ) : (
              session && (
                <Tooltip label="End the session and discard its variables. The next command starts a new session.">
                  <button disabled={stopping} onClick={stopSession}>
                    Start fresh
                  </button>
                </Tooltip>
              )
            )}
            {history.length > 0 && (
              <Select
                label="Command history"
                size="sm"
                className="max-w-60"
                value={selected}
                placeholder="Earlier commands"
                onChange={(value) => {
                  setSelected(value);
                  setOpen(true);
                  onRun();
                  const item = history.find((h) => h.id === value);
                  if (item) report({ path: item.path, items: item.issues });
                }}
                options={history.map((h) => ({ value: h.id, label: h.label }))}
              />
            )}
            {!live && (
              <button
                onClick={() => {
                  setHistory([]);
                  report(null);
                  setError("");
                  setSelected("");
                }}
              >
                Clear results
              </button>
            )}
          </div>
          {open && (
            <div className="min-h-0 overflow-auto px-3 py-2">
              {error && (
                <Notice
                  tone="error"
                  role="alert"
                  title="Couldn't run the command."
                >
                  {error}
                </Notice>
              )}
              {live && session?.progress && (
                <pre
                  aria-label="Live command output"
                  className="select-text whitespace-pre-wrap [overflow-wrap:anywhere]"
                >
                  {session.progress}
                </pre>
              )}
              {entry && !live && (
                <>
                  <details>
                    <summary className="cursor-pointer">
                      {entry.success ? "Completed" : "Failed"} · {entry.label} ·
                      Show code
                    </summary>
                    <pre className="select-text whitespace-pre-wrap">
                      {entry.code}
                    </pre>
                  </details>
                  <IssueLinks
                    path={entry.path}
                    workspaceId={workspaceId}
                    items={entry.issues}
                  />
                  <Figures
                    key={entry.id}
                    items={entryPlots(entry)}
                    history={history
                      .filter((h) => h.id !== entry.id)
                      .flatMap(entryPlots)}
                  />
                  {entry.truncated && <p>Some output was omitted.</p>}
                  <pre className="select-text whitespace-pre-wrap [overflow-wrap:anywhere]">
                    {entry.output}
                  </pre>
                </>
              )}
            </div>
          )}
        </section>
      )}
      <OverviewDialog
        open={!!pending}
        title={
          pending?.restart
            ? "Restart and rerun the selected command"
            : pending?.clean
              ? "Run in a clean interpreter"
              : continuing
                ? "Resume the interactive session"
                : "Start an interactive session"
        }
        onClose={() => setPending(undefined)}
      >
        {pending && (
          <div className="space-y-3 text-xs">
            <p>
              Run the editor text below on this computer with your user
              permissions. It can read and change files and access the network.
              Only run trusted code.
            </p>
            <p className="select-text break-all">
              {root} · {pending.block.path} · line {pending.block.line}
            </p>
            {continuing ? (
              <p>
                Continue in {session?.interpreter} with its existing variables.
              </p>
            ) : languageOf(pending.block.path) === "python" ? (
              <fieldset className="space-y-1">
                <legend className="ui-field-label">Python interpreter</legend>
                <Select
                  label="Detected Python interpreters"
                  className="w-full"
                  value={tools.includes(python) ? python : ""}
                  onChange={setPython}
                  options={[
                    {
                      value: "",
                      label: automatic
                        ? `Automatic Python 3 (${automatic})`
                        : "Automatic Python 3",
                    },
                    ...tools.map((t) => ({ value: t, label: t })),
                  ]}
                />
                <TextField
                  label="Python interpreter path"
                  hideLabel
                  placeholder="Or enter an absolute path"
                  help="For plots, choose a Python environment with Matplotlib installed."
                  value={python}
                  onChange={(e) => setPython(e.target.value)}
                />
              </fieldset>
            ) : (
              <p>
                Stata in batch mode · uses the login shell’s stata command on
                macOS.
              </p>
            )}
            {session && !continuing && (
              <Notice tone="warning">
                This ends the current session and discards its variables.
              </Notice>
            )}
            <pre className="max-h-52 overflow-auto select-text rounded border border-line p-2">
              {pending.block.code}
            </pre>
            <p>
              {pending.clean
                ? "The interpreter exits after this command."
                : "Further selections and cells in this language run immediately in the same process. Sessions last up to two hours."}{" "}
              Interactive results stay in this view. Use Play for a saved run
              record.
            </p>
            <div className="flex justify-end gap-2">
              <Button onClick={() => setPending(undefined)}>Cancel</Button>
              <Button
                variant="primary"
                disabled={live || stopping}
                onClick={() => {
                  if (pending.currentId !== session?.id) {
                    setPending(undefined);
                    notify("Session changed. Review the command again.");
                    return;
                  }
                  void execute(pending.block, pending.clean, pending.restart);
                }}
              >
                {pending.restart
                  ? "Restart and rerun"
                  : pending.clean
                    ? "Run clean"
                    : continuing
                      ? "Resume and run"
                      : "Start session and run"}
              </Button>
            </div>
          </div>
        )}
      </OverviewDialog>
    </ScriptContext.Provider>
  );
}
