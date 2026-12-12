import {
  useId,
  useContext,
  useEffect,
  useMemo,
  useState,
  type RefObject,
  type KeyboardEvent,
} from "react";
import { Compartment, EditorState, StateEffect } from "@codemirror/state";
import type { EditorView } from "@codemirror/view";
import { setDiagnostics, lintGutter, nextDiagnostic } from "@codemirror/lint";
import {
  startCompletion,
  type CompletionContext,
} from "@codemirror/autocomplete";
import {
  workspaceFileAdapter,
  type DataVariable,
} from "../../lib/fileWorkspaceClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { notify } from "../DialogService";
import { ScriptContext } from "../project-surface/scriptContext";
import { blockAt, formatEdits, scriptLint, symbols } from "./scriptTools";

export function useScriptTools(
  view: RefObject<EditorView | null>,
  path: string | undefined,
  value: string,
  readOnly: boolean,
  goToLine: (line: number) => void,
) {
  const app = useContext(ScriptContext);
  const ws = app?.workspaceId;
  const enabled = !!ws && !!path && /\.(do|py)$/i.test(path);
  const stata = /\.do$/i.test(path ?? "");
  const dictionaryOptions = useId();
  const [dictionary, setDictionary] = useState("");
  const [variables, setVariables] = useState<DataVariable[]>([]);
  const [count, setCount] = useState(0);
  const [layer] = useState(() => new Compartment());
  const [baseline, setBaseline] = useState({ value: "", key: app?.issues });
  const issues = app?.issues;
  const list = useMemo(
    () => (enabled ? symbols(value, stata) : []),
    [enabled, value, stata],
  );
  const datasets = useMemo(
    () => app?.paths.filter((p) => /\.(dta|parquet)$/i.test(p)) ?? [],
    [app?.paths],
  );
  useEffect(() => {
    setBaseline({ value, key: issues });
  }, [issues, path]);
  useEffect(() => {
    setVariables([]);
    if (!ws || !dictionary || !enabled) return;
    let live = true;
    void workspaceFileAdapter({ workspaceId: ws })
      .dictionary?.(dictionary)
      .then(
        (d) => {
          if (live) setVariables(d.variables);
        },
        (e) => {
          if (live) notify(workbenchErrorMessage(e));
        },
      );
    return () => {
      live = false;
    };
  }, [ws, dictionary, enabled]);
  useEffect(() => {
    const editor = view.current;
    if (!enabled || !editor) return;
    if (!layer.get(editor.state))
      editor.dispatch({ effects: StateEffect.appendConfig.of(layer.of([])) });
    const complete = (ctx: CompletionContext) => {
      const prefix = ctx.matchBefore(/[\w]*$/);
      if (!prefix || (!ctx.explicit && !prefix.text)) return null;
      return {
        from: prefix.from,
        validFor: /^\w*$/,
        options: [
          ...variables.map((v) => ({
            label: v.name,
            type: "property",
            detail: v.label || v.storageType,
            info: dictionary + " · " + v.storageType,
          })),
          ...symbols(ctx.state.doc.toString(), stata).map((item) => ({
            label: item.name,
            detail: "Line " + item.line,
            type: "variable",
          })),
        ],
      };
    };
    editor.dispatch({
      effects: layer.reconfigure([
        lintGutter(),
        EditorState.languageData.of(() => [{ autocomplete: complete }]),
      ]),
    });
  }, [enabled, layer, path, variables, dictionary, stata, view]);
  useEffect(() => {
    if (!enabled) return;
    const timer = setTimeout(() => {
      const editor = view.current;
      if (!editor) return;
      const current =
        issues?.path === path &&
        baseline.key === issues &&
        value === baseline.value
          ? (issues?.items ?? [])
          : [];
      const diagnostics = scriptLint(editor.state, stata, current);
      editor.dispatch(setDiagnostics(editor.state, diagnostics));
      setCount(diagnostics.length);
    }, 400);
    return () => clearTimeout(timer);
  }, [value, enabled, path, baseline, issues, stata, view]);
  const execute = (mode: "all" | "cell" | "line") => {
    if (view.current && path && app && !app.busy)
      app.request(blockAt(view.current.state, path, mode), mode === "all");
  };
  const definition = () => {
    const state = view.current?.state;
    const word = state?.wordAt(state.selection.main.head);
    const target =
      word &&
      list.find((item) => item.name === state?.sliceDoc(word.from, word.to));
    if (target) goToLine(target.line);
    else notify("Place the cursor on a name defined in this file.", "info");
  };
  const key = (e: KeyboardEvent) => {
    if (
      !enabled ||
      e.nativeEvent.isComposing ||
      e.altKey ||
      !(e.target instanceof Element) ||
      !e.target.closest(".cm-content")
    )
      return;
    if (e.key === "F12") {
      e.preventDefault();
      e.stopPropagation();
      definition();
      return;
    }
    if (e.key !== "Enter" || !(e.metaKey || e.ctrlKey || e.shiftKey)) return;
    e.preventDefault();
    e.stopPropagation();
    if (!e.repeat) execute(e.shiftKey ? "cell" : "line");
  };
  const controls = enabled && app && (
    <div className="file-toolbar" role="toolbar" aria-label="Script tools">
      <button
        disabled={app.busy}
        onClick={() => execute("line")}
        title="Run selection or current line (Ctrl/⌘ Enter)"
      >
        Run selection / line
      </button>
      <button
        disabled={app.busy}
        onClick={() => execute("cell")}
        title="Shift Enter · mark cells with # %% or * %%"
      >
        Run cell
      </button>
      <button
        disabled={app.busy}
        onClick={() => execute("all")}
        title="Run the current editor text in a fresh interpreter and capture plots"
      >
        Run clean
      </button>
      <select
        aria-label="Go to definition"
        className="max-w-36"
        value=""
        onChange={(e) => goToLine(Number(e.target.value))}
      >
        <option value="">Outline · {list.length}</option>
        {list.map((s) => (
          <option key={s.line} value={s.line}>
            {s.name} · {s.line}
          </option>
        ))}
      </select>
      <button
        onClick={definition}
        title="Jump to the definition under the cursor (F12)"
      >
        Definition
      </button>
      <input
        aria-label="Variable dictionary"
        list={dictionaryOptions}
        placeholder="Variable dictionary…"
        className="w-40"
        title="Choose a dataset or enter a relative .dta or .parquet path"
        onChange={(e) => {
          const name = e.target.value;
          if (!name || datasets.includes(name)) setDictionary(name);
        }}
        onBlur={(e) => setDictionary(e.target.value.trim())}
        onKeyDown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            setDictionary(e.currentTarget.value.trim());
          }
        }}
      />
      <datalist id={dictionaryOptions}>
        {datasets.map((p) => (
          <option key={p} value={p} />
        ))}
      </datalist>
      {dictionary && variables.length > 0 && (
        <span title={dictionary}>
          {variables.length} {variables.length === 1 ? "variable" : "variables"}
        </span>
      )}
      {!readOnly && (
        <>
          <button
            title="Show completions (Ctrl Space)"
            onClick={() => {
              const editor = view.current;
              if (editor) {
                editor.focus();
                startCompletion(editor);
              }
            }}
          >
            Complete
          </button>
          <button
            title="Format assignment spacing and final newline"
            onClick={() => {
              const editor = view.current;
              if (editor) {
                editor.dispatch({
                  changes: formatEdits(editor.state, stata),
                  userEvent: "input.format",
                });
                editor.focus();
              }
            }}
          >
            Format
          </button>
        </>
      )}
      <button
        title="Go to next error or warning"
        disabled={!count}
        onClick={() => {
          if (view.current) nextDiagnostic(view.current);
        }}
      >
        {count} {count === 1 ? "issue" : "issues"}
      </button>
    </div>
  );
  return { layer, enabled, key, controls };
}
