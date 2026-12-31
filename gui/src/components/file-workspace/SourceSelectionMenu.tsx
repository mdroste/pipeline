// The editor's right-click menu: cut, copy and paste, a note or a revision of
// the selected passage, and the commands that look up a reference at the caret.
import type { ReactNode, RefObject, KeyboardEvent, MouseEvent } from "react";
import type { EditorView } from "@codemirror/view";
import {
  ContextMenu,
  useContextMenu,
  isContextMenuKey,
} from "../../ui/ContextMenu";
import { MenuGroups, MenuItem } from "../../ui/Menu";
import { copyText } from "../../lib/clipboard";
import { notify } from "../DialogService";
import { sourceAnchor, type SourceAnchor } from "../../lib/passageReview";
import type { PassageRequest } from "./PassageReview";
import { sourceOffset, sourceText } from "./sourceLineEndings";

export function useSourceSelectionMenu(
  view: RefObject<EditorView | null>,
  readOnly: boolean,
  review?: (request: PassageRequest<SourceAnchor>) => void,
  /** Items about the text at the caret. With them, the menu opens without a
   *  selection too. */
  lookups?: ReactNode[],
) {
  const menu = useContextMenu<{
    editor: EditorView;
    doc: EditorView["state"]["doc"];
    from: number;
    to: number;
    /** The selected passage; null at a caret. */
    anchor: SourceAnchor | null;
  }>();
  const openAtCaret = (
    event: MouseEvent<HTMLElement> | KeyboardEvent<HTMLElement>,
    editor: EditorView,
    at?: { x: number; y: number },
  ) => {
    const { state } = editor;
    const pos = at
      ? editor.posAtCoords(at, false)
      : state.selection.main.empty
        ? state.selection.main.head
        : null;
    if (!lookups || pos === null) return;
    event.preventDefault();
    // The commands read the reference at the caret, so it goes where the
    // pointer is.
    if (at) editor.dispatch({ selection: { anchor: pos } });
    menu.open(
      { editor, doc: state.doc, from: pos, to: pos, anchor: null },
      editor.contentDOM,
      at ?? null,
    );
  };
  const open = (
    event: MouseEvent<HTMLElement> | KeyboardEvent<HTMLElement>,
    at?: { x: number; y: number },
  ) => {
    const editor = view.current;
    if ((!review && !lookups) || !editor || event.defaultPrevented) return;
    const { state } = editor,
      range = state.selection.main;
    if (state.selection.ranges.length !== 1) return;
    if (range.empty) return openAtCaret(event, editor, at);
    if (at) {
      const pos = editor.posAtCoords(at, false);
      if (pos === null || pos < range.from || pos >= range.to)
        return openAtCaret(event, editor, at);
    }
    if (range.to - range.from > 16000) return;
    const start = sourceOffset(state, range.from),
      quote = sourceText(state, range.from, range.to);
    if (!quote.trim() || quote.length > 16000) return;
    event.preventDefault();
    menu.open(
      {
        editor,
        doc: state.doc,
        from: range.from,
        to: range.to,
        anchor: sourceAnchor(sourceText(state), start, start + quote.length),
      },
      editor.contentDOM,
      at ?? null,
    );
  };
  const target = menu.target;
  const anchor = target?.anchor;
  const replace = (value: string) => {
    if (!target) return;
    const editor = view.current;
    if (
      !editor ||
      editor !== target.editor ||
      editor.state.doc !== target.doc ||
      editor.state.selection.main.from !== target.from ||
      editor.state.selection.main.to !== target.to ||
      editor.state.readOnly
    ) {
      notify("The selection changed. Select the passage again.", "info");
      return;
    }
    const insert = editor.state.toText(
      value.replace(/\r\n|\r|\n/g, editor.state.lineBreak),
    );
    editor.dispatch({
      changes: { from: target.from, to: target.to, insert },
      selection: { anchor: target.from + insert.length },
      userEvent: "input",
    });
    editor.focus();
  };
  return {
    onContextMenu: (event: MouseEvent<HTMLElement>) => {
      if (!event.shiftKey) open(event, { x: event.clientX, y: event.clientY });
    },
    onKeyDownCapture: (event: KeyboardEvent<HTMLElement>) => {
      if (isContextMenuKey(event)) open(event);
    },
    menu: (
      <ContextMenu
        menu={menu}
        label={anchor ? "Selected source text" : "Source text"}
      >
        {target && (
          <MenuGroups
            groups={[
              [
                anchor && (
                  <MenuItem
                    onSelect={() => void copyText(anchor.quote, "selection")}
                  >
                    Copy
                  </MenuItem>
                ),
                anchor && !readOnly && (
                  <MenuItem
                    onSelect={() =>
                      void copyText(anchor.quote, "selection").then((ok) => {
                        if (ok) replace("");
                      })
                    }
                  >
                    Cut
                  </MenuItem>
                ),
                !readOnly && (
                  <MenuItem
                    onSelect={async () => {
                      try {
                        const value = await navigator.clipboard.readText();
                        if (value) replace(value);
                      } catch {
                        target.editor.focus();
                        notify(
                          "Use the paste keyboard shortcut in the editor.",
                          "info",
                        );
                      }
                    }}
                  >
                    Paste
                  </MenuItem>
                ),
              ],
              [
                anchor && review && (
                  <MenuItem
                    onSelect={() => review({ anchor, intent: "comment" })}
                  >
                    Add note…
                  </MenuItem>
                ),
                anchor && review && !readOnly && (
                  <MenuItem
                    onSelect={() => review({ anchor, intent: "revise" })}
                  >
                    Suggest a revision…
                  </MenuItem>
                ),
              ],
              lookups ?? [],
            ]}
          />
        )}
      </ContextMenu>
    ),
  };
}
