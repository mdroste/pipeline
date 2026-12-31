import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeAll, expect, it } from "vitest";
import ReportViewer from "../ReportViewer";
import { chooseOption, selectValue } from "../../test/selectHelpers";

const filler = "A paragraph of reviewer evidence.\n\n".repeat(900);
// Each reviewer is its own part, and each part numbers the same comments.
const markdown = [1, 2, 3]
  .map(
    (n) =>
      `# Reviewer ${n}\n\n**#1. Major issues**\n\n${filler}**#2. Minor comments**\n\nMinor ${n}.\n\n`,
  )
  .join("");
beforeAll(() => {
  Element.prototype.scrollIntoView ??= () => {};
});
const part = () => screen.getByRole("combobox", { name: "Report part" });

it("keeps a reader’s part when the same request is passed again", async () => {
  const user = userEvent.setup();
  const { rerender } = render(
    <ReportViewer
      markdown={markdown}
      scrollRequest={{ key: 1, heading: "Reviewer 2" }}
    />,
  );
  expect(selectValue(part())).toBe("1");
  await user.click(screen.getByRole("button", { name: "Next part" }));
  expect(selectValue(part())).toBe("2");
  rerender(
    <ReportViewer
      markdown={markdown}
      scrollRequest={{ key: 1, heading: "Reviewer 2" }}
    />,
  );
  expect(selectValue(part())).toBe("2");
  rerender(
    <ReportViewer
      markdown={markdown}
      scrollRequest={{ key: 2, heading: "Reviewer 2" }}
    />,
  );
  expect(selectValue(part())).toBe("1");
});

it("follows a contents link to the heading in the part on screen", async () => {
  const user = userEvent.setup();
  render(<ReportViewer markdown={markdown} />);
  await chooseOption(user, part(), /^3\. /);
  expect(screen.getByText("Minor 3.")).toBeInTheDocument();
  const contents = screen.getByRole("navigation", { name: /contents/i });
  await user.click(
    within(contents).getByRole("link", { name: /Minor comments/ }),
  );
  expect(selectValue(part())).toBe("2");
  expect(screen.getByText("Minor 3.")).toBeInTheDocument();
});

it("shows the count of a part that has no headings as any other", () => {
  render(
    <ReportViewer
      markdown={`${markdown}\`\`\`text\n${"A line of saved output.\n".repeat(4000)}\`\`\`\n`}
    />,
  );
  const contents = screen.getByRole("navigation", { name: /contents/i });
  const parts = within(contents)
    .getAllByText(/^Part \d+ · /)
    .flatMap((title) => title.closest("summary") ?? []);
  const counts = parts.map((row) => row.querySelector(".ui-fold-detail"));
  expect(counts.at(-1)).toHaveTextContent(/^0$/);
  expect(counts).not.toContain(null);
});
