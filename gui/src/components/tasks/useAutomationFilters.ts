import { useEffect, useRef, useState } from "react";

/** `project` holds a project's ID. */
export const NO_FILTERS = { query: "", project: "", kind: "", state: "" };
export type Filters = typeof NO_FILTERS;
/** Find waits for a pause in typing before it queries the list. */
const FILTER_TYPING_MS = 250;

/** What the automations list is narrowed to, and what it was last asked for. */
export function useAutomationFilters() {
  // `kind` holds a type and `state` a status group; Dashboard saves the same
  // record when the list is added to it, with the project as its scope.
  const [filters, setFilters] = useState(NO_FILTERS);
  // The filters the list was asked for. Typed text reaches them after a pause;
  // every other change applies at once and takes pending text with it.
  const [queried, setQueried] = useState(NO_FILTERS);
  const latestFilters = useRef(NO_FILTERS);
  const typing = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  useEffect(() => () => clearTimeout(typing.current), []);
  const changeFilters = (change: (old: Filters) => Filters, wait = false) => {
    const next = change(latestFilters.current);
    latestFilters.current = next;
    clearTimeout(typing.current);
    setFilters(next);
    if (wait)
      typing.current = setTimeout(() => setQueried(next), FILTER_TYPING_MS);
    else setQueried(next);
  };
  return { filters, queried, changeFilters };
}
