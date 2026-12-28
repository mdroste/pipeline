import {
  useId,
  useContext,
  useEffect,
  useMemo,
  useRef,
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
import { Button, Popover, Select, TextField } from "../../ui";
import { Icon } from "../../ui/icons";
import { ScriptContext } from "../project-surface/scriptContext";
import { blockAt, formatEdits, scriptLint, symbols } from "./scriptTools";
import { comboAria, comboLabel } from "../app/shortcuts";

export const interactiveScript = (path: string) => /\.(do|py)$/i.test(path);

export function useScriptTools(
  view: RefObject<EditorView | null>,
  path: string | undefined,
  value: string,
  readOnly: boolean,
  goToLine: (line: number) => void,
) {
  const app = useContext(ScriptContext);
  const ws = app?.workspaceId;
  const enabled = !!ws && !!path && interactiveScript(path);
  const stata = /\.do$/i.test(path ?? "");
  const trigger = useRef<HTMLButtonElement>(null);
  const dictionaryInput = useRef<HTMLInputElement>(null);
  const [open, setOpen] = useState(false);
  const dictionaryOptions = useId();
  const [dictionary, setDictionary] = useState("");
  const closeTools = () => {
    // An outside press closes the popover before the field can lose focus.
    if (dictionaryInput.current)
      setDictionary(dictionaryInput.current.value.trim());
    setOpen(false);
  };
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
          if (live)
            notify(
              `Couldn't read the variables in ${dictionary}. ${workbenchErrorMessage(e)}`,
            );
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
    // Mod+Shift+Enter belongs to the profile action, even while it is
    // unavailable (for instance when it has been replaced by Stop).
    if (!e.repeat && !(e.shiftKey && (e.metaKey || e.ctrlKey)))
      execute(e.shiftKey ? "cell" : "line");
  };
  const controls = enabled && (
    <>
      <Button
        size="sm"
        variant="quiet"
        tooltip="Go to the next error or warning"
        disabled={!count}
        onClick={() => {
          if (view.current) nextDiagnostic(view.current);
        }}
      >
        {count} {count === 1 ? "issue" : "issues"}
      </Button>
      <Button
        ref={trigger}
        size="sm"
        variant="quiet"
        aria-expanded={open}
        aria-haspopup="dialog"
        onClick={() => (open ? closeTools() : setOpen(true))}
      >
        Tools <Icon name="chevron-down" className="h-3.5 w-3.5" />
      </Button>
      <Popover
        label="Script tools"
        anchorRef={trigger}
        align="end"
        width={288}
        open={open}
        onClose={closeTools}
        className="flex flex-col gap-2 p-3"
      >
        <Select
          size="sm"
          label="Go to definition"
          value=""
          placeholder={`Outline · ${list.length}`}
          disabled={!list.length}
          onChange={(line) => {
            setOpen(false);
            goToLine(Number(line));
          }}
          options={list.map((s) => ({
            value: String(s.line),
            label: `${s.name} · ${s.line}`,
          }))}
        />
        <Button
          size="sm"
          variant="quiet"
          align="start"
          aria-keyshortcuts="F12"
          onClick={() => {
            setOpen(false);
            view.current?.focus();
            definition();
          }}
        >
          Definition
          <kbd
            className="ml-auto font-sans text-ui-meta text-ink-muted"
            aria-hidden="true"
          >
            F12
          </kbd>
        </Button>
        {!readOnly && (
          <>
            <Button
              size="sm"
              variant="quiet"
              align="start"
              aria-keyshortcuts={comboAria(["ctrl", "Space"])}
              onClick={() => {
                setOpen(false);
                const editor = view.current;
                if (editor) {
                  editor.focus();
                  startCompletion(editor);
                }
              }}
            >
              Complete
              <kbd
                className="ml-auto font-sans text-ui-meta text-ink-muted"
                aria-hidden="true"
              >
                {comboLabel(["ctrl", "Space"])}
              </kbd>
            </Button>
            <Button
              size="sm"
              variant="quiet"
              align="start"
              tooltip="Format assignment spacing and the final newline"
              onClick={() => {
                setOpen(false);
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
            </Button>
          </>
        )}
        <TextField
          ref={dictionaryInput}
          className="border-t border-line pt-2"
          label="Variable dictionary"
          list={dictionaryOptions}
          defaultValue={dictionary}
          placeholder="Choose or enter a dataset path"
          help={
            dictionary && variables.length
              ? `${variables.length} ${variables.length === 1 ? "variable" : "variables"}`
              : "Use a relative .dta or .parquet path."
          }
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
      </Popover>
    </>
  );
  return { enabled, key, controls, execute, busy: app?.busy };
}
