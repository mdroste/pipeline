import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import Button from "./Button";
import SettingRow from "./SettingRow";

describe("SettingRow", () => {
  it("labels and describes a single native field", () => {
    render(
      <SettingRow
        controlId="reports"
        label="Reports to keep"
        description="0 means no limit."
      >
        <input id="reports" aria-describedby="reports-help" defaultValue="5" />
      </SettingRow>,
    );
    const field = screen.getByRole("textbox", { name: "Reports to keep" });
    expect(field).toHaveAccessibleDescription("0 means no limit.");
    expect(screen.queryByRole("group")).not.toBeInTheDocument();
  });

  it("ties a control that names itself to the row’s description", () => {
    const install = vi.fn();
    render(
      <SettingRow id="parser" label="Full Parser" description="About 4 GB.">
        <Button onClick={install}>Install</Button>
      </SettingRow>,
    );
    const row = screen.getByRole("group", { name: "Full Parser" });
    expect(row).toHaveAccessibleDescription("About 4 GB.");
    expect(row).toHaveAttribute("id", "parser");
    // Settings search moves focus here.
    expect(row).toHaveAttribute("tabindex", "-1");
    fireEvent.click(screen.getByRole("button", { name: "Install" }));
    expect(install).toHaveBeenCalledOnce();
  });

  it("is a plain row when there is nothing to describe", () => {
    render(
      <SettingRow label="Setup guide">
        <Button>Open</Button>
      </SettingRow>,
    );
    expect(screen.queryByRole("group")).not.toBeInTheDocument();
    expect(screen.getByText("Setup guide")).toBeVisible();
  });
});
