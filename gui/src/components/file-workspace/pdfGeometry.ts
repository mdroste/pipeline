// Turns a point on screen into a point on a PDF page. A page can be drawn at any
// zoom and rotation, so the viewport does the conversion.

/** The part of a PDF.js page viewport the conversions read. */
interface PageViewport {
  width: number;
  height: number;
  /** The page's own box: left, bottom, right, top. */
  viewBox: number[];
  convertToPdfPoint: (x: number, y: number) => number[];
}

/** A point on screen, in the page's PDF coordinates. `bounds` is where the page
 *  is drawn. */
export function clientToPdfPoint(
  viewport: PageViewport,
  bounds: DOMRect,
  clientX: number,
  clientY: number,
): number[] {
  return viewport.convertToPdfPoint(
    ((clientX - bounds.left) * viewport.width) / bounds.width,
    ((clientY - bounds.top) * viewport.height) / bounds.height,
  );
}

/** A PDF point measured from the page's top-left corner. */
export function pagePoint(
  viewport: Pick<PageViewport, "viewBox">,
  point: number[],
): { x: number; y: number } {
  const [x0, , , y1] = viewport.viewBox;
  return { x: point[0] - x0, y: y1 - point[1] };
}
