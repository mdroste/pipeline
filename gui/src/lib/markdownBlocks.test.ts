import { expect, it } from "vitest";
import { createBlockSplitter } from "./markdownBlocks";

it("ends a block once a blank line and a full line follow it", () => {
  const split = createBlockSplitter();
  expect(split("# Heading\ntext\n")).toEqual(["# Heading\ntext\n"]);
  expect(split("# Heading\ntext\n\nmore")).toEqual(["# Heading\ntext\n\nmore"]);
  expect(split("# Heading\ntext\n\nmore\n")).toEqual([
    "# Heading\ntext\n\n",
    "more\n",
  ]);
});

it("waits to see whether a number starts the next item", () => {
  const split = createBlockSplitter();
  const list = "Text\n\nSteps\n\n1. one\n\n";
  expect(split(`${list}2`)).toEqual(["Text\n\n", "Steps\n\n", "1. one\n\n2"]);
  expect(split(`${list}2. two\n`)).toEqual([
    "Text\n\n",
    "Steps\n\n",
    "1. one\n\n2. two\n",
  ]);
});

it("keeps an answer whole when one block needs another", () => {
  const linked =
    "See [the paper].\n\n[the paper]: https://example.com\n\nEnd\n";
  expect(createBlockSplitter()(linked)).toEqual([linked]);
  const macro = "$\\gdef\\foo{x}$\n\n$\\foo$\n\nEnd\n";
  expect(createBlockSplitter()(macro)).toEqual([macro]);
});

it("starts over when the text does not continue what it had", () => {
  const split = createBlockSplitter();
  split("One\n\nTwo\n\nThree\n");
  expect(split("Four\n\nFive\n")).toEqual(["Four\n\n", "Five\n"]);
});
