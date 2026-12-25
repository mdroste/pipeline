import { render } from "@testing-library/react";
import type { Options } from "react-markdown";
import { beforeEach, expect, it, vi } from "vitest";
import { TranscriptMarkdown } from "./WorkspaceTranscriptMessage";

const markdown = vi.hoisted(() => ({ parsed: [] as string[] }));
vi.mock("react-markdown", async (load) => {
  const original = await load<typeof import("react-markdown")>();
  return {
    ...original,
    default: (props: Options) => {
      markdown.parsed.push(String(props.children));
      return original.default(props);
    },
  };
});
beforeEach(() => {
  markdown.parsed = [];
});

const FIXTURES: Record<string, string> = {
  prose: `# Heading

A paragraph with *emphasis*, **strong** text and \`code\`,
wrapped onto a second line.

Setext heading
---

***

> A quotation
continued lazily

> - with a list
>
>   and a paragraph

Hard  
break and a link to <https://example.com> or www.example.com.
`,
  lists: `Steps:

1. one

2. two

   with a paragraph

2
3. three

- loose

- list
  - nested

    \`\`\`r
    x <- 1

    y <- 2
    \`\`\`
  - nested again

    1. deeper

    2. still

  back at the outer item

* a new list
* [ ] to do
* [x] done

+ another
-not an item

Then text.

    indented code

    after a blank line
`,
  // A piece can end after "2" and before its full stop.
  "numbered steps": "Next.\n\n1. one\n\n2. two\n\n3. three\n\n".repeat(8),
  tables: `Before
| a | b |
|---|:-:|
| 1 | \`x|y\` |
| $\\beta_1$ | 2 |

| only one row |

| Column | Estimate |
|--------|---------:|
| (1)    | 0.12     |
After the table

| c |
|---|
`,
  code: `Run this:

\`\`\`python
def f(x):

    return x  # $5 and [a]: not a link

- not a list
\`\`\`

~~~~
\`\`\`
~~~

still code
~~~~

\`\`\`unclosed

[x]: http://example.com

text`,
  math: `The effect is \\(\\beta\\) or $\\gamma_1$, and costs $5 to $8.

\\[
y = x

+ z
\\]

$$
\\frac{a}{b}

$$

\\begin{align}
a &= b \\\\
c &= d
\\end{align}

$$ x^2 $$

$$
\\badcommand{x}
$$

\\alpha + \\beta = 1

The mean \\hat{\\beta} is bare.

$$
never closed

- a`,
  "shared macros": `Before $\\foo$.

$\\gdef\\foo{x}$

After $\\foo$.

${"The rest of the answer has words and no formulas. ".repeat(6)}
`,
  definitions: `See [the paper][paper], [paper] and [other].

- An item with [paper]

[paper]: https://example.com
"A title"

More about [other].

> [other]: <https://example.org> 'Other
> title'

End.
`,
  footnotes: `A claim.[^1] Another.[^note] No note.[^none]

A paragraph between.

[^1]: The first note.

    Its second paragraph.

[^note]: Second, citing [^1].

Closing text.[^1]
`,
  html: `<div>
inside

</div>

<!-- a comment

- with a list

-->

<details><summary>More</summary>

**bold**

</details>

A<br>B and x<sup>2</sup>

<script>
let a = 1;

let b = 2;
</script>
after
`,
  spacing: `

  Indented start


\ttabbed code

   three spaces
 \t
- item\r
\r
after windows lines\r
\r
end`,
};
FIXTURES.everything = Object.entries(FIXTURES)
  .filter(([name]) => !["code", "math", "shared macros"].includes(name))
  .map(([, text]) => text)
  .join("\n\n");

/** The same small generator each run, so a failure can be repeated. */
const random = (seed: number) => () => {
  seed = (seed * 1_103_515_245 + 12_345) % 2_147_483_648;
  return seed / 2_147_483_648;
};
/** The markup, but for what React leaves of an update: attribute order, and an empty style. */
const markup = (root: Element) => {
  const copy = root.cloneNode(true) as Element;
  for (const element of copy.querySelectorAll("*")) {
    const attributes = [...element.attributes].map(({ name, value }) => [
      name,
      value.replaceAll("message-m-", "user-content-"),
    ]);
    for (const [name] of attributes) element.removeAttribute(name);
    for (const [name, value] of attributes.sort())
      if (name !== "style" || value) element.setAttribute(name, value);
  }
  return copy.innerHTML;
};
/** What a saved message shows, parsed as one text. */
const whole = (text: string) => {
  const page = render(<TranscriptMarkdown text={text} messageId="m" />);
  const html = markup(page.container);
  page.unmount();
  return html;
};

/** The most characters an update adds, and the seeds of its runs. One at a
 * time cuts the text alike in every run, so one run compares more often. */
const STEPS = [
  { most: 1, seeds: [4], share: 0.3 },
  { most: 6, seeds: [1, 5, 9], share: 0.1 },
  { most: 40, seeds: [2, 6, 10], share: 0.1 },
  { most: 200, seeds: [3, 7, 11], share: 0.1 },
];

it.each(
  Object.keys(FIXTURES).flatMap((name) =>
    STEPS.map((step) => ({ name, ...step })),
  ),
)(
  "shows a streamed answer as one parse would: $name, by $most",
  ({ name, most, seeds, share }) => {
    for (const seed of seeds) {
      // KaTeX keeps a shared macro, so each run needs one of its own.
      const text = FIXTURES[name].replaceAll(
        "\\foo",
        `\\foo${"abcdefghijklm"[seed]}`,
      );
      const next = random(seed);
      const page = render(<TranscriptMarkdown text="" />);
      for (let at = 0; at < text.length;) {
        at += 1 + Math.floor(next() * most);
        const shown = text.slice(0, at);
        page.rerender(<TranscriptMarkdown text={shown} />);
        // A formula above a macro shows it from the update after the macro.
        const compare = name !== "shared macros" && next() < share;
        if (compare || at >= text.length)
          expect(markup(page.container), `seed ${seed}, ${at}`).toBe(
            whole(shown),
          );
      }
      page.unmount();
    }
  },
  60_000,
);

it("parses a finished block once, however long the answer grows", () => {
  const blocks = Array.from(
    { length: 30 },
    (_, index) => `Paragraph **${index}** has a sentence.\n\n`,
  );
  const page = render(<TranscriptMarkdown text="" />);
  let text = "";
  for (const block of blocks)
    for (const piece of [block.slice(0, 12), block.slice(12)]) {
      text += piece;
      page.rerender(<TranscriptMarkdown text={text} />);
    }
  // Each block is drawn as it starts, as it grows, and once on its own when
  // the next has begun.
  const mentions = markdown.parsed.filter((part) => part.includes("**3**"));
  expect(mentions.length).toBeLessThanOrEqual(4);
  expect(Math.max(...markdown.parsed.map((part) => part.length))).toBeLessThan(
    3 * blocks[0].length,
  );
});

it("starts over when the answer is replaced by another", () => {
  const page = render(<TranscriptMarkdown text={FIXTURES.lists} />);
  page.rerender(<TranscriptMarkdown text={FIXTURES.tables} />);
  expect(markup(page.container)).toBe(whole(FIXTURES.tables));
});
