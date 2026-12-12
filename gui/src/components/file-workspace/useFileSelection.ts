import { useMemo, useState } from "react";

type Modifiers = { ctrlKey: boolean; metaKey: boolean; shiftKey: boolean };
const empty = { focus: "", anchor: "", paths: new Set<string>() };

export default function useFileSelection(scope: string, order: string[]) {
  const [state, setState] = useState({ ...empty, scope });
  if (state.scope !== scope) setState({ ...empty, scope });
  const visible = useMemo(() => new Set(order), [order]);
  const selected = useMemo(
    () => new Set([...state.paths].filter((path) => visible.has(path))),
    [state.paths, visible],
  );
  const selectOne = (path: string) =>
    setState({
      scope,
      focus: path,
      anchor: path,
      paths: new Set(path ? [path] : []),
    });
  function modify(path: string, keys: Modifiers) {
    const toggle = keys.ctrlKey || keys.metaKey;
    if (!toggle && !keys.shiftKey) return false;
    if (!visible.has(path)) return true;
    if (keys.shiftKey) {
      const anchor = visible.has(state.anchor) ? state.anchor : order[0];
      const a = order.indexOf(anchor),
        b = order.indexOf(path);
      const range = order.slice(Math.min(a, b), Math.max(a, b) + 1);
      setState({
        scope,
        focus: path,
        anchor,
        paths: new Set(toggle ? [...selected, ...range] : range),
      });
    } else {
      const paths = new Set(selected);
      if (paths.has(path)) paths.delete(path);
      else paths.add(path);
      setState({ scope, focus: path, anchor: path, paths });
    }
    return true;
  }
  function context(path: string) {
    if (!selected.has(path)) selectOne(path);
    else setState({ ...state, focus: path });
  }
  function selectAll(focus: string) {
    setState({ scope, focus, anchor: focus, paths: new Set(order) });
  }
  return {
    selected,
    focus: state.focus,
    selectOne,
    modify,
    context,
    selectAll,
  };
}
