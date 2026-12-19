import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import DeckVariant from "./DeckVariant";

it("sends the chosen frame's exact saved UTF-8 byte range to Ask", () => {
  const content =
    "\\documentclass{beamer}\r\n% Résultats\r\n\\begin{document}\r\n\\begin{frame}{Résultat}\r\nβ = 1\r\n\\end{frame}\r\n\\end{document}\r\n";
  const ask = vi.fn();
  render(
    <DeckVariant
      workspaceId="ws"
      source={{
        path: "talks/slides.tex",
        content,
        hash: "exact",
        checkpointId: null,
      }}
      onClose={vi.fn()}
      onCreated={vi.fn()}
      onAskFrame={ask}
    />,
  );
  fireEvent.click(screen.getByText("Draft a shorter frame"));
  fireEvent.click(screen.getByRole("button", { name: "Ask about this frame" }));
  const selected = ask.mock.calls[0][0];
  expect(selected).toMatchObject({
    hash: "exact",
    line: 4,
    draft: false,
    path: "talks/slides.tex",
  });
  const bytes = new TextEncoder().encode(content);
  expect(
    new TextDecoder().decode(bytes.slice(selected.start, selected.end)),
  ).toBe(selected.quote);
  expect(selected.quote).toContain("β = 1");
});

it("explains a file name it cannot use and keeps Create variant off", () => {
  render(
    <DeckVariant
      workspaceId="ws"
      source={{
        path: "talks/slides.tex",
        content:
          "\\documentclass{beamer}\n\\begin{document}\n\\begin{frame}{One}\nA\n\\end{frame}\n\\end{document}\n",
        hash: "h",
        checkpointId: null,
      }}
      onClose={vi.fn()}
      onCreated={vi.fn()}
    />,
  );
  const name = screen.getByLabelText("New file name");
  expect(name).not.toHaveAttribute("aria-invalid");
  fireEvent.change(name, { target: { value: "short.pdf" } });
  expect(name).toHaveAttribute("aria-invalid", "true");
  expect(screen.getByText(/end with \.tex/)).toBeVisible();
  expect(screen.getByRole("button", { name: "Create variant" })).toBeDisabled();
});
