import {
  fireEvent,
  render,
  screen,
  within,
  waitFor,
} from "@testing-library/react";
import { expect, it, vi } from "vitest";
import DiscoverOutputs from "./DiscoverOutputs";
import { projectClient } from "../../lib/projectClient";
import * as discovery from "../../lib/projectRoots";

it("locks an unchecked old talk from discovery and preserves its selection and folder protection", async () => {
  const row = {
    title: "Old talk",
    path: "archive/AEA/main.tex",
    pdf: "exports/AEA.pdf",
    type: "slides" as const,
    known: false,
    suggested: false,
  };
  vi.spyOn(discovery, "discoverOutputs").mockResolvedValue({
    root: "/research",
    partial: false,
    rows: [row],
  });
  vi.spyOn(projectClient, "agentLocks").mockResolvedValue(["archive"]);
  const write = vi
    .spyOn(projectClient, "setOutputLocks")
    .mockRejectedValueOnce(new Error("PDF moved"))
    .mockResolvedValueOnce(["archive", row.pdf])
    .mockResolvedValueOnce(["archive"]);
  const add = vi.spyOn(discovery, "addDiscoveredOutput");
  try {
    render(<DiscoverOutputs workspaceId="ws" onDone={vi.fn()} />);
    const include = await screen.findByRole("checkbox", {
      name: "Include " + row.path,
    });
    expect(include).not.toBeChecked();
    fireEvent.click(
      screen.getByRole("button", {
        name: "Assistant locks for " + row.path,
      }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Assistant locks" }),
    );
    expect(dialog.getByText(row.pdf)).toBeVisible();
    expect(dialog.getByText("Locked by folder archive")).toBeVisible();
    fireEvent.click(
      await dialog.findByRole("button", { name: "Lock remaining file" }),
    );
    expect(await dialog.findByRole("alert")).toHaveTextContent("PDF moved");
    fireEvent.click(
      dialog.getByRole("button", { name: "Lock remaining file" }),
    );
    await waitFor(() =>
      expect(write).toHaveBeenCalledWith(
        "ws",
        "/research",
        [row.path, row.pdf],
        true,
      ),
    );
    fireEvent.click(
      await dialog.findByRole("button", { name: "Unlock this file" }),
    );
    await waitFor(() =>
      expect(write).toHaveBeenCalledWith("ws", "/research", [row.pdf], false),
    );
    await dialog.findByRole("button", { name: "Lock remaining file" });
    fireEvent.click(dialog.getByRole("button", { name: "Close" }));
    expect(include).not.toBeChecked();
    expect(add).not.toHaveBeenCalled();
  } finally {
    vi.restoreAllMocks();
  }
});

it("selects talks across filters, keeps existing locks and retries the entire batch", async () => {
  const talks = Array.from({ length: 20 }, (_, i) => ({
    title: "Annual seminar",
    path: "talks/venue-" + i + "/main.tex",
    pdf: "talks/venue-" + i + "/main.pdf",
    type: "slides" as const,
    suggested: i === 1,
    known: i === 2,
  }));
  const paper = {
    path: "paper.tex",
    title: "Manuscript",
    type: "paper" as const,
    known: false,
    suggested: true,
  };
  vi.spyOn(discovery, "discoverOutputs").mockResolvedValue({
    root: "/research",
    rows: [paper, ...talks],
    partial: false,
  });
  const existing = ["talks/venue-0", talks[1].pdf];
  vi.spyOn(projectClient, "agentLocks").mockResolvedValue(existing);
  const expected = talks.slice(1, -1).flatMap((t) => [t.path, t.pdf]);
  const save = vi
    .spyOn(projectClient, "setOutputLocks")
    .mockRejectedValueOnce(new Error("A file moved"))
    .mockResolvedValueOnce([...existing, ...expected]);
  const add = vi.spyOn(discovery, "addDiscoveredOutput");
  try {
    render(<DiscoverOutputs workspaceId="trade" onDone={vi.fn()} />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Lock several documents…" }),
    );
    const dialog = within(
      await screen.findByRole("dialog", { name: "Lock several documents" }),
    );
    fireEvent.click(
      dialog.getByRole("combobox", { name: "Filter by document type" }),
    );
    fireEvent.click(screen.getByRole("option", { name: "Slides" }));
    expect(dialog.getByLabelText("Lock " + talks[0].path)).toBeDisabled();
    fireEvent.click(
      dialog.getByRole("checkbox", {
        name: "Select all matching documents (19)",
      }),
    );
    const search = dialog.getByRole("searchbox");
    fireEvent.change(search, { target: { value: "venue-19/" } });
    fireEvent.click(dialog.getByLabelText("Lock " + talks[19].path));
    expect(dialog.getByRole("status")).toHaveTextContent(
      "18 selected · 18 hidden by filters",
    );
    fireEvent.change(search, { target: { value: "" } });
    expect(dialog.getByLabelText("Lock " + talks[2].path)).toBeChecked();
    fireEvent.click(dialog.getByRole("button", { name: "Lock 35 files" }));
    expect(await dialog.findByRole("alert")).toHaveTextContent("A file moved");
    expect(dialog.getByLabelText("Lock " + talks[2].path)).toBeChecked();
    fireEvent.click(dialog.getByRole("button", { name: "Lock 35 files" }));
    await screen.findByText("18 documents locked for assistants.");
    expect(save.mock.calls).toEqual([
      ["trade", "/research", expected, true],
      ["trade", "/research", expected, true],
    ]);
    expect(screen.getByLabelText("Include paper.tex")).toBeChecked();
    expect(screen.getByLabelText("Include " + talks[1].path)).toBeChecked();
    fireEvent.click(screen.getByText(/Other possible outputs/));
    expect(
      await screen.findByLabelText("Include " + talks[3].path),
    ).not.toBeChecked();
    expect(add).not.toHaveBeenCalled();
  } finally {
    vi.restoreAllMocks();
  }
});
