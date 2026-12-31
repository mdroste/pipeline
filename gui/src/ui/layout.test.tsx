import { useState } from "react";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import useTabList from "../hooks/useTabList";
import Tabs from "./Tabs";
import Fold from "./Fold";
import PaneToolbar from "./PaneToolbar";
import Button from "./Button";
import IconButton from "./IconButton";
import SegmentedControl from "./SegmentedControl";
import Select from "./Select";
import { Icon } from "./icons";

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

  it("draws the row for panels its caller keeps, with counts and hooks", () => {
    function Report() {
      const [view, setView] = useState<View>("agenda");
      const list = useTabList<View>(["agenda", "findings"], view, setView);
      return (
        <>
          <Tabs<View>
            label="Report"
            variant="underline"
            value={view}
            list={list}
            tabs={[
              { value: "agenda", label: "Agenda" },
              {
                value: "findings",
                label: "Findings",
                count: 3,
                data: { "data-review-tour": "report-issues" },
              },
            ]}
          />
          {(["agenda", "findings"] as const).map((id) => (
            <div key={id} {...list.panelProps(id)} hidden={id !== view}>
              {id} content
            </div>
          ))}
        </>
      );
    }
    render(<Report />);
    expect(screen.getByRole("tablist", { name: "Report" })).toHaveClass(
      "ui-tabs",
      "ui-tabs--underline",
    );
    const findings = screen.getByRole("tab", { name: "Findings 3" });
    expect(findings).toHaveAttribute("data-review-tour", "report-issues");
    fireEvent.click(findings);
    const panel = screen.getByRole("tabpanel", { name: "Findings 3" });
    expect(panel).toHaveTextContent("findings content");
    expect(findings).toHaveAttribute("aria-controls", panel.id);
  });
});

describe("Fold", () => {
  it("shows its value, reports each change and keeps its contents", () => {
    const toggle = vi.fn();
    render(
      <Fold
        id="stage-exceptions"
        variant="row"
        title="Stage exceptions"
        detail="2 set"
        onToggle={toggle}
      >
        <input aria-label="Model" defaultValue="a" />
      </Fold>,
    );
    const fold = document.getElementById(
      "stage-exceptions",
    ) as HTMLDetailsElement;
    expect(fold).toHaveClass("ui-fold", "ui-fold--row");
    expect(fold.open).toBe(false);
    expect(fold.querySelector("summary")).toHaveTextContent(
      "Stage exceptions2 set",
    );
    // Script opens a fold by its id, as Settings search does.
    act(() => {
      fold.open = true;
      fireEvent(fold, new Event("toggle"));
    });
    expect(toggle).toHaveBeenLastCalledWith(true);
    fireEvent.change(screen.getByLabelText("Model"), {
      target: { value: "b" },
    });
    act(() => {
      fold.open = false;
      fireEvent(fold, new Event("toggle"));
    });
    expect(toggle).toHaveBeenLastCalledWith(false);
    expect(screen.getByLabelText("Model")).toHaveValue("b");
  });

  it("opens when its parent asks, and otherwise keeps the choice made", () => {
    const fold = (open: boolean, title = "Details") => (
      <Fold title={title} open={open}>
        Contents
      </Fold>
    );
    const { container, rerender } = render(fold(false));
    const details = container.querySelector("details")!;
    rerender(fold(true));
    expect(details.open).toBe(true);
    details.open = false;
    rerender(fold(true, "Details (2)"));
    expect(details.open).toBe(false);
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
    expect(bar).not.toHaveClass("ui-pane-toolbar--plain");
    expect(bar).not.toHaveAttribute("role");
  });

  it("can draw a viewer’s bar of plain text and buttons", () => {
    render(
      <PaneToolbar plain role="toolbar" aria-label="Image view">
        <button>Fit</button>
      </PaneToolbar>,
    );
    expect(screen.getByRole("toolbar", { name: "Image view" })).toHaveClass(
      "ui-pane-toolbar",
      "ui-pane-toolbar--plain",
    );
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

  it("draws and reports a button that stays on", () => {
    const controls = (on: boolean) => (
      <>
        <Button pressed={on}>Both panes</Button>
        <IconButton label="Show timestamps" pressed={on}>
          <Icon name="clock" />
        </IconButton>
      </>
    );
    const { rerender } = render(controls(false));
    for (const button of screen.getAllByRole("button"))
      expect(button).toHaveAttribute("aria-pressed", "false");
    rerender(controls(true));
    const [text, icon] = screen.getAllByRole("button");
    expect(text).toHaveAttribute("aria-pressed", "true");
    expect(text).toHaveClass("ui-button--pressed");
    expect(icon).toHaveAttribute("aria-pressed", "true");
    expect(icon).toHaveClass("ui-icon-button--pressed");
  });

  it("offers one extra-small size across the controls of a toolbar", () => {
    render(
      <>
        <Button size="xs">Run</Button>
        <IconButton size="xs" label="More">
          <Icon name="more" />
        </IconButton>
        <Select
          size="xs"
          label="Sort"
          value="name"
          onChange={vi.fn()}
          options={[{ value: "name", label: "Name" }]}
        />
        <SegmentedControl
          size="xs"
          label="View"
          value="source"
          onChange={vi.fn()}
          options={[
            { value: "source", label: "Source" },
            { value: "preview", label: "Preview" },
          ]}
        />
      </>,
    );
    expect(screen.getByRole("button", { name: "Run" })).toHaveClass(
      "ui-button--xs",
    );
    expect(screen.getByRole("button", { name: "More" })).toHaveClass(
      "ui-icon-button--xs",
    );
    expect(document.querySelector(".ui-select-trigger")).toHaveClass(
      "ui-select-trigger--xs",
    );
    expect(screen.getByRole("radiogroup", { name: "View" })).toHaveClass(
      "ui-segmented--xs",
    );
  });
});
