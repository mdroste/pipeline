import type { RefObject, KeyboardEvent, MouseEvent } from "react";
import type { EditorView } from "@codemirror/view";
import {
  ContextMenu,
  useContextMenu,
  isContextMenuKey,
} from "../../ui/ContextMenu";
import { MenuItem, MenuSeparator } from "../../ui/Menu";
import { copyText } from "../../lib/clipboard";
import { notify } from "../DialogService";
import { sourceAnchor, type SourceAnchor } from "../../lib/passageReview";
import type { PassageRequest } from "./PassageReview";

export function useSourceSelectionMenu(
  view: RefObject<EditorView | null>,
  readOnly: boolean,
  review?: (request: PassageRequest<SourceAnchor>) => void,
) {
  const menu = useContextMenu<{
    editor: EditorView;
    doc: EditorView["state"]["doc"];
    from: number;
    to: number;
    anchor: SourceAnchor;
  }>();
  const open = (
    event: MouseEvent<HTMLElement> | KeyboardEvent<HTMLElement>,
    at?: { x: number; y: number },
  ) => {
    const editor = view.current;
    if (!review || !editor || event.defaultPrevented) return;
    const { state } = editor,
      range = state.selection.main;
    if (
      state.selection.ranges.length !== 1 ||
      range.empty ||
      range.to - range.from > 16000
    )
      return;
    if (at) {
      const pos = editor.posAtCoords(at, false);
      if (pos === null || pos < range.from || pos >= range.to) return;
    }
    const start = state.sliceDoc(0, range.from).length,
      quote = state.sliceDoc(range.from, range.to);
    if (!quote.trim() || quote.length > 16000) return;
    event.preventDefault();
    menu.open(
      {
        editor,
        doc: state.doc,
        from: range.from,
        to: range.to,
        anchor: sourceAnchor(state.sliceDoc(), start, start + quote.length),
      },
      editor.contentDOM,
      at ?? null,
    );
  };
  const target = menu.target;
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
      notify("The selection changed. Select the passage again.");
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
      <ContextMenu menu={menu} label="Selected source text">
        {target && (
          <>
            <MenuItem
              onSelect={() => void copyText(target.anchor.quote, "selection")}
            >
              Copy
            </MenuItem>
            {!readOnly && (
              <>
                <MenuItem
                  onSelect={() =>
                    void copyText(target.anchor.quote, "selection").then(
                      (ok) => {
                        if (ok) replace("");
                      },
                    )
                  }
                >
                  Cut
                </MenuItem>
                <MenuItem
                  onSelect={async () => {
                    try {
                      const value = await navigator.clipboard.readText();
                      if (value) replace(value);
                    } catch {
                      target.editor.focus();
                      notify("Use the paste keyboard shortcut in the editor.");
                    }
                  }}
                >
                  Paste
                </MenuItem>
              </>
            )}
            <MenuSeparator />
            <MenuItem
              onSelect={() =>
                review?.({ anchor: target.anchor, intent: "comment" })
              }
            >
              Comment on selection…
            </MenuItem>
            {!readOnly && (
              <MenuItem
                onSelect={() =>
                  review?.({ anchor: target.anchor, intent: "revise" })
                }
              >
                Revise selection…
              </MenuItem>
            )}
          </>
        )}
      </ContextMenu>
    ),
  };
}
