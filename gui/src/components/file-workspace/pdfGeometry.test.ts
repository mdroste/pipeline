import { expect, it } from "vitest";
import { clientToPdfPoint, pagePoint } from "./pdfGeometry";

// A 400 by 800 point page, cropped to start at (10, 20), drawn at double size
// and then squeezed to half of that on screen.
const viewport = {
  width: 800,
  height: 1600,
  viewBox: [10, 20, 410, 820],
  convertToPdfPoint: (x: number, y: number) => [10 + x / 2, 820 - y / 2],
};
const bounds = new DOMRect(100, 50, 400, 800);

it("finds the PDF point under a point on screen", () => {
  expect(clientToPdfPoint(viewport, bounds, 100, 50)).toEqual([10, 820]);
  expect(clientToPdfPoint(viewport, bounds, 300, 250)).toEqual([210, 620]);
});

it("measures a point from the page's top-left corner", () => {
  expect(pagePoint(viewport, [10, 820])).toEqual({ x: 0, y: 0 });
  expect(pagePoint(viewport, [210, 620])).toEqual({ x: 200, y: 200 });
});
