import { describe, expect, it } from "vitest";
import {
  QUOTE_MARK_CLASS,
  clearQuoteHighlights,
  highlightQuote,
} from "./quoteHighlight";

function container(html: string) {
  const element = document.createElement("div");
  element.innerHTML = html;
  return element;
}

const marked = (element: HTMLElement) =>
  Array.from(element.querySelectorAll(`mark.${QUOTE_MARK_CLASS}`))
    .map((mark) => mark.textContent)
    .join("|");

describe("highlightQuote", () => {
  it("marks a quotation that spans formatting and line breaks", () => {
    const element = container(
      "<p>The estimated elasticity of <em>employment</em>\nresponds within two quarters, as shown.</p>",
    );
    const marks = highlightQuote(
      element,
      "Employment responds within  two quarters",
    );
    expect(marks).toHaveLength(2);
    expect(marked(element)).toBe("employment|\nresponds within two quarters");
    expect(element.textContent).toBe(
      "The estimated elasticity of employment\nresponds within two quarters, as shown.",
    );
  });

  it("treats curly quotes, dashes and ellipses like their plain forms", () => {
    const element = container(
      "<p>He said “the 2010–2015 sample” was used… twice.</p>",
    );
    expect(
      highlightQuote(element, '"the 2010-2015 sample" was used...'),
    ).not.toHaveLength(0);
    // The quotation's own opening mark and trailing ellipsis are not part of
    // the passage.
    expect(marked(element)).toBe("the 2010–2015 sample” was used");
  });

  it("falls back to the longest fragment of an elided quotation", () => {
    const element = container(
      "<p>Using the estimated increase in employment among women near stations, we obtain an annual earnings gain of $42.3 million.</p>",
    );
    highlightQuote(
      element,
      "Using the estimated increase [...] we obtain an annual earnings gain of $42.3 million",
    );
    expect(marked(element)).toBe(
      "we obtain an annual earnings gain of $42.3 million",
    );
  });

  it("marks nothing when the quotation is not in the text", () => {
    const element = container("<p>Nothing relevant here.</p>");
    expect(highlightQuote(element, "the sign flips")).toEqual([]);
    expect(element.innerHTML).toBe("<p>Nothing relevant here.</p>");
  });

  it("skips KaTeX's hidden source and restores the text when cleared", () => {
    const element = container(
      '<p>The value <span class="katex"><span class="katex-mathml">beta</span><span class="katex-html">β</span></span> beta is large.</p>',
    );
    highlightQuote(element, "beta is large");
    expect(marked(element)).toBe("beta is large");
    clearQuoteHighlights(element);
    expect(element.querySelector("mark")).toBeNull();
    expect(element.textContent).toBe("The value betaβ beta is large.");
  });
});
