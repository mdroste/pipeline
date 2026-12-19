import { useState } from "react";
import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import Tabs from "./Tabs";
import PaneToolbar from "./PaneToolbar";
import Button from "./Button";

type View = "agenda" | "findings" | "sources" | "log";
const tabs = [
  { value: "agenda", label: "Agenda" },
  { value: "findings", label: "Findings" },
  { value: "sources", label: "Sources", disabled: true },
  { value: "log", label: "Activity log" },
] as const;

function Detail({ activation }: { activation?: "manual" }) {
  const [view, setView] = useState<View>("agenda");
  return (
    <Tabs
      label="Automation details"
      value={view}
      onChange={setView}
      tabs={tabs}
      activation={activation}
    >
      <p>{view} content</p>
    </Tabs>
  );
}

describe("Tabs", () => {
  it("links the current tab to a panel named after it", () => {
    render(<Detail />);
    expect(
      screen.getByRole("tablist", { name: "Automation details" }),
    ).toHaveClass("ui-tabs");
    const agenda = screen.getByRole("tab", { name: "Agenda" });
    const panel = screen.getByRole("tabpanel", { name: "Agenda" });
    expect(agenda).toHaveAttribute("aria-selected", "true");
    expect(agenda).toHaveAttribute("aria-controls", panel.id);
    expect(screen.getByRole("tab", { name: "Findings" })).not.toHaveAttribute(
      "aria-controls",
    );
    expect(
      screen.getAllByRole("tab").map((tab) => tab.getAttribute("tabindex")),
    ).toEqual(["0", "-1", "-1", "-1"]);
  });

  it("moves with arrows, Home and End, skipping disabled tabs", () => {
    render(<Detail />);
    const agenda = screen.getByRole("tab", { name: "Agenda" });
    agenda.focus();
    fireEvent.keyDown(agenda, { key: "ArrowRight" });
    const findings = screen.getByRole("tab", { name: "Findings" });
    expect(findings).toHaveFocus();
    expect(findings).toHaveAttribute("aria-selected", "true");
    expect(screen.getByRole("tabpanel")).toHaveTextContent("findings content");
    fireEvent.keyDown(findings, { key: "ArrowRight" });
    expect(screen.getByRole("tab", { name: "Activity log" })).toHaveFocus();
    fireEvent.keyDown(document.activeElement!, { key: "Home" });
    expect(agenda).toHaveFocus();
    fireEvent.keyDown(agenda, { key: "End" });
    expect(screen.getByRole("tab", { name: "Activity log" })).toHaveFocus();
    expect(screen.getByRole("tab", { name: "Sources" })).toBeDisabled();
  });

  it("waits for Enter or a click with manual activation", () => {
    render(<Detail activation="manual" />);
    const agenda = screen.getByRole("tab", { name: "Agenda" });
    agenda.focus();
    fireEvent.keyDown(agenda, { key: "ArrowRight" });
    const findings = screen.getByRole("tab", { name: "Findings" });
    expect(findings).toHaveFocus();
    expect(agenda).toHaveAttribute("aria-selected", "true");
    fireEvent.click(findings);
    expect(findings).toHaveAttribute("aria-selected", "true");
  });

  it("can draw the tab row alone", () => {
    const change = vi.fn();
    render(<Tabs label="Views" value="agenda" onChange={change} tabs={tabs} />);
    expect(screen.queryByRole("tabpanel")).toBeNull();
    expect(screen.getByRole("tab", { name: "Agenda" })).not.toHaveAttribute(
      "aria-controls",
    );
    fireEvent.click(screen.getByRole("tab", { name: "Findings" }));
    expect(change).toHaveBeenCalledWith("findings");
  });
});

describe("PaneToolbar", () => {
  it("draws the shared pane control row and passes props through", () => {
    render(
      <PaneToolbar aria-label="File tools" className="justify-between">
        <button>Save</button>
      </PaneToolbar>,
    );
    const bar = screen.getByLabelText("File tools");
    expect(bar).toHaveClass("ui-pane-toolbar", "justify-between");
    expect(bar).not.toHaveAttribute("role");
  });
});

describe("Button", () => {
  it("keeps the variant classes and adds row-action options", () => {
    render(
      <>
        <Button variant="primary" size="sm">
          Save
        </Button>
        <Button variant="quiet" align="start" block>
          Save as PDF…
        </Button>
      </>,
    );
    const save = screen.getByRole("button", { name: "Save" });
    expect(save).toHaveClass(
      "ui-button",
      "ui-button--primary",
      "ui-button--sm",
    );
    expect(save).not.toHaveClass("ui-button--start", "ui-button--block");
    expect(save).toHaveAttribute("type", "button");
    expect(screen.getByRole("button", { name: "Save as PDF…" })).toHaveClass(
      "ui-button--quiet",
      "ui-button--start",
      "ui-button--block",
    );
  });
});
