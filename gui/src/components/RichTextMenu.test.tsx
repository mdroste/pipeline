import katex from "katex";
import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { copyText } from "../lib/clipboard";
import { useRichTextMenu } from "./RichTextMenu";

vi.mock("../lib/clipboard", () => ({ copyText: vi.fn() }));

function Text({ html }: { html: string }) {
  const { onContextMenu, menu } = useRichTextMenu();
  return (
    <>
      <div
        onContextMenu={onContextMenu}
        dangerouslySetInnerHTML={{ __html: html }}
      />
      {menu}
    </>
  );
}

it("copies a table's math once, as symbols or as LaTeX", async () => {
  const table = `<table><tr><th>Outcome</th><th>${katex.renderToString("\\beta")}</th></tr><tr><td>Wages</td><td>0.042${katex.renderToString("^{***}")}</td></tr></table>`;
  render(<Text html={table} />);
  const copy = async (name: RegExp) => {
    fireEvent.contextMenu(screen.getByText("Wages"));
    fireEvent.click(await screen.findByRole("menuitem", { name }));
    return vi.mocked(copyText).mock.lastCall![0];
  };
  expect(await copy(/^Copy table/)).toBe("Outcome\tβ\nWages\t0.042∗∗∗");
  expect(await copy(/^Copy as Markdown/)).toBe(
    "| Outcome | $\\beta$ |\n| --- | --- |\n| Wages | 0.042$^{***}$ |",
  );
});
