import { useState } from "react";

/**
 * Whether Basic shows a setting that belongs to Advanced: it does once a step
 * uses it, so nothing that is set stays hidden, and it keeps showing while the
 * researcher clears it. `scope` is the step; another step starts over.
 */
export default function useShownWhenSet(
  advanced: boolean,
  set: boolean,
  scope: string,
): boolean {
  const [shown, setShown] = useState<string | null>(null);
  if (!advanced && set && shown !== scope) setShown(scope);
  return advanced || set || shown === scope;
}
