// Shared by Files and the manuscript editor. The owner opens a file and
// keeps its own history. This hook only asks for text within that scope.
// Its three commands are menu items, for the pane's ⋯ menu and the editor's
// right-click menu; the panel under the text shows only while it has something.
import {
  useEffect,
  useId,
  useRef,
  useState,
  type KeyboardEvent,
  type RefObject,
} from "react";
import type { EditorView } from "@codemirror/view";
import { readFileDraft, subscribeFileDrafts } from "../../lib/sharedFileDrafts";
import {
  buildReferenceIndex,
  manuscriptRoot,
  referencePreview,
  referencesAt,
  type ReferenceIndex,
  type ReferencePosition,
  type ReferenceSource,
} from "../../lib/manuscriptReferences";
import { plural } from "../../lib/format";
import { Button, Fold, IconButton, MenuItem, Select, Spinner } from "../../ui";
import { Icon } from "../../ui/icons";
import { comboLabel, shortcutHint } from "../app/shortcuts";
import { sourceOffset, sourceText } from "./sourceLineEndings";
import { fileStepForKey } from "./useFileHistory";
import "./referenceNavigation.css";

export interface ReferenceNavigation {
  scope: string;
  path: string;
  draft: boolean;
  partial?: boolean;
  root: string;
  paths: string[];
  setRoot: (path: string) => void;
  read: (path: string) => Promise<ReferenceSource>;
  jump: (target: ReferencePosition, origin: ReferencePosition) => void;
  back?: () => void;
  showBack?: boolean;
}

type Mode = "preview" | "definition" | "uses";
const COMMANDS: { mode: Mode; label: string; keys: string[] }[] = [
  { mode: "preview", label: "Preview reference", keys: ["alt", "F12"] },
  { mode: "definition", label: "Go to definition", keys: ["F12"] },
  { mode: "uses", label: "Find uses", keys: ["shift", "F12"] },
];

function currentPosition(view: EditorView, path: string): ReferencePosition {
  const { state, scrollDOM } = view;
  const { anchor, head } = state.selection.main;
  return {
    path,
    start: sourceOffset(state, anchor),
    end: sourceOffset(state, head),
    line: state.doc.lineAt(head).number,
    scroll: { top: scrollDOM.scrollTop, left: scrollDOM.scrollLeft },
  };
}

interface Preview {
  index: ReferenceIndex;
  result: ReturnType<typeof referencesAt>;
  origin: ReferencePosition;
  uses: boolean;
}

export function useReferenceNavigation(
  view: RefObject<EditorView | null>,
  nav: ReferenceNavigation | undefined,
  value: string,
) {
  const [preview, setPreview] = useState<Preview | null>(null);
  const [loading, setLoading] = useState(false);
  const manuscriptLabel = useId();
  const generation = useRef(0);
  const consulted = useRef(new Map<string, string>());
  const close = () => {
    generation.current++;
    consulted.current.clear();
    setPreview(null);
    setLoading(false);
  };
  useEffect(() => {
    close();
    if (!nav) return;
    // Saving a clean buffer also publishes it. Only invalidate the preview
    // when the actual text used by this lookup has changed.
    const unsubscribe = subscribeFileDrafts(nav.scope, ({ file, draft }) => {
      const text = consulted.current.get(file.path);
      if (text !== undefined && text !== draft) close();
    });
    return () => {
      generation.current++;
      unsubscribe();
    };
  }, [nav?.scope, nav?.path, value]);

  if (!nav) return null;
  const jump = (target: ReferencePosition, origin: ReferencePosition) => {
    close();
    const { path, start, end, line } = target;
    nav.jump({ path, start, end, line }, origin);
  };
  const lookup = async (mode: Mode, root = nav.root) => {
    const editor = view.current;
    if (!editor) return;
    const id = ++generation.current;
    const origin = currentPosition(editor, nav.path);
    const text = sourceText(editor.state);
    const snapshot = new Map([[nav.path, text]]);
    consulted.current = snapshot;
    setLoading(true);
    setPreview(null);
    const cancelled = () =>
      generation.current !== id || view.current !== editor;
    const index = await buildReferenceIndex(
      root,
      nav.path,
      async (path) => {
        if (path === nav.path)
          return { text, draft: nav.draft, partial: nav.partial };
        const retained = readFileDraft(nav.scope, path);
        const saved = retained ? null : await nav.read(path);
        // A draft may have arrived in another pane while this file opened.
        const draft = retained ?? readFileDraft(nav.scope, path);
        const source = draft ? { text: draft.draft, draft: true } : saved!;
        snapshot.set(path, source.text);
        return source;
      },
      cancelled,
    );
    if (cancelled()) return;
    setLoading(false);
    const result = referencesAt(index, nav.path, origin.end);
    if (
      mode === "definition" &&
      result?.definitions.length === 1 &&
      index.warnings.length === 0
    ) {
      jump(result.definitions[0], origin);
      return;
    }
    setPreview({ index, result, origin, uses: mode === "uses" });
  };
  const back = () => {
    close();
    nav.back?.();
  };
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === "F12") {
      void lookup(
        event.altKey ? "preview" : event.shiftKey ? "uses" : "definition",
      );
    } else if (
      nav.back &&
      ((event.altKey && event.key === "ArrowLeft") ||
        fileStepForKey(event.nativeEvent) === "back")
    )
      back();
    else if (event.key === "Escape" && (preview || loading)) {
      close();
      view.current?.focus();
    } else return;
    event.preventDefault();
    event.stopPropagation();
  };
  const result = preview?.result;
  const hits = result && (preview.uses ? result.uses : result.definitions);
  const goBack = nav.showBack && nav.back ? back : undefined;
  const open = preview || loading;
  return {
    onKeyDown,
    items: COMMANDS.map(({ mode, label, keys }) => (
      <MenuItem
        key={mode}
        shortcut={comboLabel(keys)}
        onSelect={() => {
          void lookup(mode);
          // The menu hands focus to its button. Escape closes the preview from
          // the text, so go back there.
          requestAnimationFrame(() => view.current?.focus());
        }}
      >
        {label}
      </MenuItem>
    )),
    panel: (open || goBack) && (
      <div className="reference-tools">
        <div className="reference-actions">
          {goBack && (
            <Button
              size="xs"
              variant="quiet"
              tooltip={shortcutHint("previousFile")}
              onClick={goBack}
            >
              Back
            </Button>
          )}
          {loading && <Spinner inline label="Loading manuscript…" />}
          {preview && (
            <span role="status">
              {result && hits
                ? `${result.hit.key} · ${plural(hits.length, preview.uses ? "use" : "definition")} found`
                : "Place the caret on a label, citation, included file or Quarto identifier."}
            </span>
          )}
          {preview && (
            <div className="reference-root">
              <span id={manuscriptLabel}>Manuscript</span>
              <Select
                size="xs"
                labelledBy={manuscriptLabel}
                value={nav.root}
                onChange={(root) => {
                  nav.setRoot(root);
                  void lookup(preview.uses ? "uses" : "preview", root);
                }}
                options={[
                  ...new Set([
                    nav.root,
                    ...nav.paths.filter((p) => manuscriptRoot.test(p)),
                  ]),
                ].map((p) => ({ value: p, label: p }))}
              />
            </div>
          )}
          {open && (
            <IconButton
              size="xs"
              className="reference-close"
              label="Close preview"
              tooltip="Close preview (Esc)"
              onClick={() => {
                close();
                view.current?.focus();
              }}
            >
              <Icon name="close" />
            </IconButton>
          )}
        </div>
        {preview && (
          <section aria-label="Reference preview">
            {preview.index.warnings.length > 0 && (
              <Fold
                title="Partial index"
                detail={plural(preview.index.warnings.length, "issue")}
              >
                {preview.index.warnings.map((note) => (
                  <p key={note}>{note}</p>
                ))}
              </Fold>
            )}
            {hits?.slice(0, 100).map((hit) => (
              <div
                className="reference-hit"
                key={JSON.stringify([hit.path, hit.start])}
              >
                <Button
                  size="sm"
                  variant="link"
                  align="start"
                  className="whitespace-normal"
                  onClick={() => jump(hit, preview.origin)}
                >
                  {hit.path}:{hit.line}
                  {preview.index.sources.get(hit.path)?.draft &&
                    " · Unsaved draft"}
                </Button>
                <pre>{referencePreview(preview.index, hit)}</pre>
              </div>
            ))}
            {hits && hits.length > 100 && <p>Showing the first 100 matches.</p>}
          </section>
        )}
      </div>
    ),
  };
}
