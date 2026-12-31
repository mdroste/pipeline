import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ListRow from "./ListRow";

it("is one button that names the work, its facts, its state and its time", () => {
  const onClick = vi.fn();
  const { rerender } = render(
    <ListRow
      title="Referee report"
      meta="Review and revise · Port Harlan"
      line="Waiting for your answer."
      state="awaitingInput"
      time={Date.now() - 5 * 60_000}
      current={false}
      onClick={onClick}
    />,
  );
  const row = screen.getByRole("button", {
    name: /Referee report.*Port Harlan.*your answer.*Needs you.*5 min ago/,
  });
  expect(row).toHaveAttribute("aria-pressed", "false");
  expect(row).not.toHaveAttribute("data-selected");
  fireEvent.click(row);
  expect(onClick).toHaveBeenCalledOnce();
  rerender(<ListRow title="Referee report" current />);
  expect(screen.getByRole("button")).toHaveAttribute("aria-pressed", "true");
  expect(screen.getByRole("button")).toHaveAttribute("data-selected");
});

it("keeps its own controls outside the button that opens it", () => {
  const onClick = vi.fn();
  const onStop = vi.fn();
  render(
    <ListRow
      level={3}
      title="Referee report"
      time={Number.NaN}
      aria-label="Open Referee report"
      onClick={onClick}
      actions={<button onClick={onStop}>Stop</button>}
    >
      <details>
        <summary>Details</summary>
      </details>
    </ListRow>,
  );
  const open = screen.getByRole("button", { name: "Open Referee report" });
  expect(screen.getByRole("heading", { level: 3 })).toContainElement(open);
  // A row that opens a page is never the pressed one.
  expect(open).not.toHaveAttribute("aria-pressed");
  const stop = screen.getByRole("button", { name: "Stop" });
  expect(open).not.toContainElement(stop);
  expect(open).not.toContainElement(screen.getByText("Details"));
  fireEvent.click(stop);
  expect(onStop).toHaveBeenCalledOnce();
  expect(onClick).not.toHaveBeenCalled();
  // An unknown time shows nothing.
  expect(document.querySelector("time")).toBeNull();
});
