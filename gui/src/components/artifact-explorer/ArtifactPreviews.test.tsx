import { describe, it, expect } from "vitest";
import { render, screen } from "@testing-library/react";
import { BinaryCard, CsvView } from "./ArtifactPreviews";

const content = (kind: string) => ({
  kind,
  bytes: 1024,
  text: null,
  base64: null,
  truncated: false,
  abs_path: "/runs/x/artifacts/summary.jar",
});

describe("BinaryCard", () => {
  it("never offers to launch a model-written program", () => {
    render(
      <BinaryCard runId="run" entry={null} content={content("executable")} />,
    );
    expect(
      screen.queryByRole("button", { name: "Open in system viewer" }),
    ).not.toBeInTheDocument();
    expect(screen.getByText(/This preview cannot run it/)).toBeVisible();
  });

  it("still opens ordinary documents in the system viewer", () => {
    render(<BinaryCard runId="run" entry={null} content={content("binary")} />);
    expect(
      screen.getByRole("button", { name: "Open in system viewer" }),
    ).toBeVisible();
    expect(screen.getByText(/Can’t be shown here\./)).toBeVisible();
  });
});

describe("CsvView", () => {
  it("names the columns after the first row", () => {
    render(<CsvView text={"name,value\nalpha,1"} relPath="data/a.csv" />);
    expect(
      screen.getAllByRole("columnheader").map((cell) => cell.textContent),
    ).toEqual(["name", "value"]);
    expect(screen.getByRole("cell", { name: "alpha" })).toBeVisible();
  });

  it("shows the text beneath the notice for a table too wide to parse", () => {
    const wide = Array.from({ length: 70 }, (_, index) => `col${index}`).join(
      ",",
    );
    render(<CsvView text={wide} relPath="data/wide.csv" />);
    expect(screen.getByText(/more than 60 columns/)).toBeVisible();
    expect(screen.getByText(/col69/)).toBeVisible();
  });

  it("shows the text beneath the notice for a stray quote", () => {
    render(<CsvView text={'size\n5" sample'} relPath="data/a.csv" />);
    expect(screen.getByText(/Couldn.t read a quoted field/)).toBeVisible();
    expect(screen.getByText(/5" sample/)).toBeVisible();
  });
});
