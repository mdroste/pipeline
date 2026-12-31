import { readFileSync } from "node:fs";
import postcss from "postcss";
import { describe, expect, it } from "vitest";
// @ts-expect-error The Tailwind config is plain, untyped JavaScript.
import rawConfig from "../../tailwind.config.js";

interface Extend {
  borderRadius: Record<string, string>;
  fontSize: Record<string, [string, string]>;
  letterSpacing: Record<string, string>;
}
const config = rawConfig as { theme: { extend: Extend } };

// The scale lives in App.css; Tailwind's own names read it so old class
// names land on the same values. These checks pin that wiring.
const css = (path: string) =>
  postcss.parse(readFileSync(new URL(path, import.meta.url), "utf8"));
const app = css("../App.css");
const foundations = css("./foundations.css");
const page = css("./page.css");

function rootTokens() {
  const tokens = new Map<string, string>();
  app.walkRules(":root", (rule) =>
    rule.walkDecls((decl) => {
      if (decl.prop.startsWith("--")) tokens.set(decl.prop, decl.value);
    }),
  );
  return tokens;
}

function declarations(
  root: postcss.Root,
  match: (selector: string) => boolean,
) {
  const found: postcss.Declaration[] = [];
  root.walkRules((rule) => {
    if (match(rule.selector)) rule.walkDecls((decl) => void found.push(decl));
  });
  return found;
}

describe("design scale", () => {
  it("defines four radii, the type ramp, line heights and weights", () => {
    const tokens = rootTokens();
    expect(tokens.get("--ui-radius-xs")).toBe("4px");
    expect(tokens.get("--ui-radius-sm")).toBe("6px");
    expect(tokens.get("--ui-radius-md")).toBe("10px");
    expect(tokens.get("--ui-radius-lg")).toBe("16px");
    for (const step of ["meta", "label", "body", "title", "display", "page"])
      expect(tokens.has(`--ui-text-${step}`)).toBe(true);
    for (const step of ["tight", "snug", "normal", "relaxed"])
      expect(tokens.has(`--ui-leading-${step}`)).toBe(true);
    expect(tokens.get("--ui-weight-medium")).toBe("500");
    expect(tokens.get("--ui-weight-semibold")).toBe("600");
    expect(tokens.get("--ui-tracking-label")).toBe("0.06em");
  });

  it("points Tailwind’s radius and text names at the tokens", () => {
    const extend = config.theme.extend;
    expect(extend.borderRadius).toMatchObject({
      DEFAULT: "var(--ui-radius-xs)",
      sm: "var(--ui-radius-xs)",
      md: "var(--ui-radius-sm)",
      lg: "var(--ui-radius-md)",
      xl: "var(--ui-radius-md)",
      "2xl": "var(--ui-radius-lg)",
    });
    expect(extend.fontSize.xs[0]).toBe("var(--ui-text-meta)");
    expect(extend.fontSize.sm[0]).toBe("var(--ui-text-body)");
    expect(extend.fontSize.base[0]).toBe("var(--ui-text-title)");
    expect(extend.fontSize.xl[0]).toBe("var(--ui-text-display)");
    expect(extend.fontSize["2xl"][0]).toBe("var(--ui-text-page)");
    expect(extend.fontSize["ui-display"][0]).toBe("var(--ui-text-display)");
    expect(extend.letterSpacing["ui-label"]).toBe("var(--ui-tracking-label)");
  });

  it("draws one focus ring for every focusable element", () => {
    const ring = declarations(
      foundations,
      (selector) =>
        selector.startsWith(":where(") &&
        selector.includes("button") &&
        selector.includes("[tabindex]") &&
        selector.endsWith(":focus-visible"),
    );
    expect(ring.map((decl) => `${decl.prop}: ${decl.value}`)).toEqual([
      "outline: 2px solid var(--ui-focus)",
      "outline-offset: 2px",
    ]);
    // Scoped copies are gone from the page chrome.
    expect(
      declarations(page, (selector) => selector.includes(":focus-visible")),
    ).toEqual([]);
  });

  it("keeps a chosen segment or filter at the weight of the others", () => {
    const chosen = (root: postcss.Root, part: string) =>
      declarations(
        root,
        (selector) =>
          selector.includes(part) &&
          /aria-(?:checked|selected|pressed)="true"/.test(selector),
      ).filter((decl) => decl.prop === "font-weight");
    expect(chosen(foundations, ".ui-segmented")).toEqual([]);
    expect(chosen(page, ".ui-page-tabs")).toEqual([]);
  });

  it("sizes the icon in a button from the button", () => {
    const icon = (part: string) =>
      Object.fromEntries(
        declarations(
          foundations,
          (selector) => selector.includes(part) && selector.includes("> svg"),
        ).map((decl) => [decl.prop, decl.value]),
      );
    for (const control of [".ui-button >", ".ui-icon-button >"])
      expect(icon(control)).toMatchObject({ width: "1rem", height: "1rem" });
    for (const small of ["ui-button--sm", "ui-button--xs"])
      expect(icon(small)).toEqual({ width: "0.875rem", height: "0.875rem" });
    // keepSize opts out.
    foundations.walkRules(/ui-(?:icon-)?button[^{]*> svg/, (rule) =>
      expect(rule.selector).toContain(":not([data-keep-size])"),
    );
  });

  it("draws every current row with the one selection bar", () => {
    expect(rootTokens().get("--ui-selection-bar")).toBe(
      "inset 2px 0 var(--ui-selection-indicator)",
    );
    const shadows = declarations(foundations, (selector) =>
      /\.ui-(?:row|selected)\b/.test(selector),
    ).filter((decl) => decl.prop === "box-shadow");
    expect(new Set(shadows.map((decl) => decl.value))).toEqual(
      new Set(["var(--ui-selection-bar)", "none"]),
    );
  });

  it("keeps the extra-small control at 24px with a 12px label", () => {
    expect(rootTokens().get("--ui-control-height-xs")).toBe("1.5rem");
    const xs = declarations(
      foundations,
      (selector) => selector === ".ui-button--xs",
    );
    const value = (prop: string) =>
      xs.find((decl) => decl.prop === prop)?.value;
    expect(value("min-height")).toBe("var(--ui-control-height-xs)");
    expect(value("font-size")).toBe("var(--ui-text-meta)");
  });
});
