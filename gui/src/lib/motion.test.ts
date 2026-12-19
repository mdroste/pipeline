import { afterEach, describe, expect, it, vi } from "vitest";
import { prefersReducedMotion, scrollBehavior } from "./motion";

function mockReducedMotion(reduce: boolean | undefined) {
  vi.stubGlobal(
    "matchMedia",
    reduce === undefined
      ? undefined
      : (query: string) => ({
          matches: reduce && query.includes("reduce"),
          media: query,
        }),
  );
}

describe("motion preferences", () => {
  afterEach(() => vi.unstubAllGlobals());

  it("scrolls smoothly by default", () => {
    mockReducedMotion(false);
    expect(prefersReducedMotion()).toBe(false);
    expect(scrollBehavior()).toBe("smooth");
  });

  it("jumps instead under reduced motion", () => {
    mockReducedMotion(true);
    expect(prefersReducedMotion()).toBe(true);
    expect(scrollBehavior()).toBe("auto");
  });

  it("treats a missing matchMedia as no preference", () => {
    mockReducedMotion(undefined);
    expect(scrollBehavior()).toBe("smooth");
  });
});
