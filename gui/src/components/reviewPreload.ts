import { createElement, lazy, useState, type ComponentType } from "react";

// React.lazy suspends on its first render even when import() is already cached.
// A preloaded component can render synchronously on the first click.
export function preloadable<P extends object>(
  load: () => Promise<{ default: ComponentType<P> }>,
) {
  let ready: ComponentType<P> | undefined;
  let pending: ReturnType<typeof load> | undefined;
  const start = () =>
    (pending ??= load().then(
      (module) => {
        ready = module.default;
        return module;
      },
      (error) => {
        pending = undefined;
        throw error;
      },
    ));
  const deferred = lazy(start);
  return {
    Component(props: P) {
      // Keep the same child type for the lifetime of a cold-opened form.
      const [Target] = useState(() => ready ?? deferred);
      return createElement(Target as ComponentType<P>, props);
    },
    preload: () =>
      start().then(
        () => {},
        () => {},
      ),
  };
}

export const reviewSetup = preloadable(() => import("./RunSetupPanel"));
export const reviewConsole = preloadable(() => import("./Console"));
export const preloadReviewSetup = reviewSetup.preload;

export function preloadSetupWhenIdle() {
  if (typeof window.requestIdleCallback === "function") {
    const id = window.requestIdleCallback(preloadReviewSetup);
    return () => window.cancelIdleCallback(id);
  }
  const id = window.setTimeout(preloadReviewSetup, 1200);
  return () => window.clearTimeout(id);
}
