import { preloadable } from "../lib/preloadable";
export { preloadable } from "../lib/preloadable";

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
