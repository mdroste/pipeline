import { expect, it } from "vitest";
import { markedPieces } from "./editPresentation";

const marked = (original: string, words: string[]) =>
  markedPieces(original, words).map(({ text, marked }) =>
    marked ? `[${text}]` : text,
  );

it("marks the words, whatever the document's spacing", () => {
  expect(marked("Pay  also reflects\nhours.", ["also reflects hours"])).toEqual(
    ["Pay ", "[also reflects hours]", "."],
  );
  expect(marked("One and two.", ["two", "One"])).toEqual([
    "[One]",
    " and ",
    "[two]",
    ".",
  ]);
  expect(marked("Nothing here.", ["elsewhere"])).toEqual(["Nothing here."]);
});

it("marks a formula whole", () => {
  expect(marked("Rates $ \\tau_p = 0 $ fall.", ["= 0 $ fall"])).toEqual([
    "Rates ",
    "[$ \\tau_p = 0 $ fall]",
    ".",
  ]);
});

it("doesn't take two dollar amounts for a formula", () => {
  expect(marked("From $214,000 to $305K, pay rose.", ["pay rose"])).toEqual([
    "From $214,000 to $305K, ",
    "[pay rose]",
    ".",
  ]);
  expect(marked("From $214,000 to $305K, pay rose.", ["to $305K"])).toEqual([
    "From $214,000 ",
    "[to $305K]",
    ", pay rose.",
  ]);
});
