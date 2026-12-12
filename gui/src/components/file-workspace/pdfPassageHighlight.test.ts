import { expect, it, vi } from "vitest";
import { paintPdfPassage } from "./pdfPassageHighlight";

it("restores only the matched text fragments nearest the saved position", () => {
  const page = document.createElement("div");
  page.innerHTML =
    '<div class="textLayer"><span>Text</span><span> here.</span><span>Text</span><span> here too.</span></div>';
  const nodes: Node[] = Array.from(
    page.querySelectorAll("span"),
    (s) => s.firstChild!,
  );
  page.getBoundingClientRect = () => new DOMRect(0, 0, 200, 200);
  const create = document.createRange.bind(document);
  const spy = vi.spyOn(document, "createRange").mockImplementation(() => {
    const range = create();
    range.getBoundingClientRect = () =>
      new DOMRect(10, nodes.indexOf(range.startContainer) * 20, 20, 10);
    range.getClientRects = () =>
      [
        new DOMRect(
          10,
          nodes.indexOf(range.startContainer) * 20,
          (range.endOffset - range.startOffset) * 5,
          10,
        ),
      ] as unknown as DOMRectList;
    return range;
  });
  try {
    const clean = paintPdfPassage(
      page,
      { width: 200, height: 200 },
      [10, 40, 50, 70],
      "Text here",
      false,
      null,
      () => {},
    );
    expect(page.querySelector(".pdf-research-selection")).toBeNull();
    const fragments = Array.from(
      page.querySelectorAll<HTMLElement>(".pdf-passage-fragment"),
    );
    expect(fragments.map((f) => f.style.top)).toEqual(["20%", "30%"]);
    expect(fragments.map((f) => f.style.width)).toEqual(["10%", "12.5%"]);
    clean();
    expect(page.querySelector(".pdf-passage-fragment")).toBeNull();
  } finally {
    spy.mockRestore();
  }
});
