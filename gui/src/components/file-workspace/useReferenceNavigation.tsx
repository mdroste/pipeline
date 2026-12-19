// Shared by Files and the manuscript editor. The owner opens a file and
// keeps its own history. This hook only asks for text within that scope.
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
import { Select, Spinner, Tooltip } from "../../ui";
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

function currentPosition(view: EditorView, path: string): ReferencePosition {
  const { state, scrollDOM } = view;
  const { anchor, head } = state.selection.main;
  const offset = (n: number) =>
    n + (state.doc.lineAt(n).number - 1) * (state.lineBreak.length - 1);
  return {
    path,
    start: offset(anchor),
    end: offset(head),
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
    const text = editor.state.sliceDoc();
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
    } else if (event.altKey && event.key === "ArrowLeft" && nav.back) back();
    else if (event.key === "Escape" && (preview || loading)) {
      close();
      view.current?.focus();
    } else return;
    event.preventDefault();
    event.stopPropagation();
  };
  const result = preview?.result;
  const hits = result && (preview.uses ? result.uses : result.definitions);
  return {
    onKeyDown,
    controls: (
      <div className="reference-tools">
        <div className="reference-actions">
          {nav.showBack && nav.back && (
            <Tooltip label="Back (Alt+Left)">
              <button type="button" onClick={back}>
                Back
              </button>
            </Tooltip>
          )}
          <Tooltip label="Preview reference (Alt+F12)">
            <button type="button" onClick={() => void lookup("preview")}>
              Preview reference
            </button>
          </Tooltip>
          <Tooltip label="Go to definition (F12)">
            <button type="button" onClick={() => void lookup("definition")}>
              Go to definition
            </button>
          </Tooltip>
          <Tooltip label="Find uses (Shift+F12)">
            <button type="button" onClick={() => void lookup("uses")}>
              Find uses
            </button>
          </Tooltip>
          {(preview || loading) && (
            <button
              type="button"
              onClick={() => {
                close();
                view.current?.focus();
              }}
            >
              Close preview
            </button>
          )}
        </div>
        {loading && (
          <p>
            <Spinner inline label="Reading manuscript…" />
          </p>
        )}
        {preview && (
          <section aria-label="Reference preview">
            <div className="reference-root">
              <span id={manuscriptLabel}>Manuscript</span>
              <Select
                size="sm"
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
            {preview.index.warnings.length > 0 && (
              <details>
                <summary>
                  Partial index · {preview.index.warnings.length}{" "}
                  {preview.index.warnings.length === 1 ? "issue" : "issues"}
                </summary>
                {preview.index.warnings.map((note) => (
                  <p key={note}>{note}</p>
                ))}
              </details>
            )}
            {result && hits ? (
              <>
                <p role="status">
                  {result.hit.key} · {hits.length}{" "}
                  {preview.uses
                    ? hits.length === 1
                      ? "use"
                      : "uses"
                    : hits.length === 1
                      ? "definition"
                      : "definitions"}{" "}
                  found
                </p>
                {hits.slice(0, 100).map((hit) => (
                  <div
                    className="reference-hit"
                    key={JSON.stringify([hit.path, hit.start])}
                  >
                    <button
                      type="button"
                      onClick={() => jump(hit, preview.origin)}
                    >
                      {hit.path}:{hit.line}
                      {preview.index.sources.get(hit.path)?.draft &&
                        " · Unsaved draft"}
                    </button>
                    <pre>{referencePreview(preview.index, hit)}</pre>
                  </div>
                ))}
                {hits.length > 100 && <p>Showing the first 100 matches.</p>}
              </>
            ) : (
              <p role="status">
                Place the caret on a label, citation, included file or Quarto
                identifier.
              </p>
            )}
          </section>
        )}
      </div>
    ),
  };
}
