import { useEffect, useRef } from "react";
import {
  subscribeNative,
  type NativeEventHandler,
  type NativeEventMap,
} from "../lib/nativeEvents";

/** Listens to one native event while the component is mounted. The newest
 *  handler is always the one called, so it needs no memo. */
export function useNativeEvent<K extends keyof NativeEventMap>(
  event: K,
  handler: NativeEventHandler<K>,
  enabled = true,
): void {
  const latest = useRef(handler);
  latest.current = handler;
  useEffect(() => {
    if (!enabled) return;
    return subscribeNative(event, (e) => latest.current(e));
  }, [event, enabled]);
}
