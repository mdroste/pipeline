import { useEffect, useRef, useState } from "react";
import { workbenchErrorMessage } from "../lib/workbenchError";

/**
 * Loads a value, and loads it again whenever `key` changes. The key names
 * everything `read` depends on; null loads nothing. An answer that arrives
 * after the key changed, or after the component is gone, is dropped, and the
 * value is null until the one for this key is here.
 */
export default function useLoaded<T>(
  key: string | null,
  read: () => Promise<T>,
) {
  const [loaded, setLoaded] = useState<{
    key: string;
    value: T | null;
    error: string;
  } | null>(null);
  const latest = useRef(read);
  latest.current = read;
  useEffect(() => {
    if (key === null) return;
    let current = true;
    latest.current().then(
      (value) => {
        if (current) setLoaded({ key, value, error: "" });
      },
      (cause) => {
        if (current)
          setLoaded({ key, value: null, error: workbenchErrorMessage(cause) });
      },
    );
    return () => {
      current = false;
      // Coming back to a key reads it again.
      setLoaded(null);
    };
  }, [key]);
  const own = loaded?.key === key ? loaded : null;
  return {
    value: own?.value ?? null,
    error: own?.error ?? "",
    loading: key !== null && !own,
  };
}
