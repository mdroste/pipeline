import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import type { FileHunk } from "../../lib/fileDiff";
import SourceDiff from "./SourceDiff";

const jobs = vi.hoisted(
  () =>
    [] as {
      finish: (hunks: FileHunk[]) => void;
      cancel: ReturnType<typeof vi.fn>;
    }[],
);
vi.mock("../../lib/fileDiffClient", () => ({
  startFileDiff: () => {
    let finish!: (hunks: FileHunk[]) => void;
    const result = new Promise<FileHunk[]>((resolve) => {
      finish = resolve;
    });
    const cancel = vi.fn();
    jobs.push({ finish, cancel });
    return { result, cancel };
  },
}));
beforeEach(() => {
  jobs.length = 0;
});

/** The text of the rows marked this way. */
const lines = (sign: "Added" | "Removed") =>
  screen
    .getAllByRole("row")
    .filter((row) => within(row).queryByRole("cell", { name: sign }))
    .map((row) => row.lastElementChild!.textContent);

it("reads as one list with the lines around each change", async () => {
  const before = Array.from({ length: 20 }, (_, i) => `l${i + 1}\n`).join("");
  const at = (line: number) => before.indexOf(`l${line}\n`);
  render(<SourceDiff before={before} after="unused" />);
  await act(async () =>
    jobs[0].finish([
      {
        id: 0,
        from: at(2),
        to: at(3),
        before: "l2\n",
        after: "two\nand a half\n",
        line: 2,
      },
      { id: 1, from: at(15), to: at(16), before: "l15\n", after: "", line: 15 },
    ]),
  );
  expect(screen.getByText("2 changes")).toBeVisible();
  expect(lines("Removed")).toEqual(["l2", "l15"]);
  expect(lines("Added")).toEqual(["two", "and a half"]);
  // One table: context, the skipped lines between the two, and more context.
  expect(
    within(screen.getByRole("table"))
      .getAllByRole("row")
      .map((row) => row.textContent),
  ).toEqual([
    "11l1",
    "2−l2",
    "2+two",
    "3+and a half",
    "34l3",
    "45l4",
    "56l5",
    " ",
    "1213l12",
    "1314l13",
    "1415l14",
    "15−l15",
    "1616l16",
    "1717l17",
    "1818l18",
  ]);
  expect(screen.queryByRole("checkbox")).toBeNull();
});

it("pages a large whole-file preview while accepting its complete text", async () => {
  const before = "a".repeat(13_000);
  const after = "b".repeat(11_999) + "😀" + "tail";
  const accept = vi.fn(async () => {});
  render(<SourceDiff before={before} after={after} onAccept={accept} />);
  await act(async () =>
    jobs[0].finish([
      { id: 0, from: 0, to: before.length, before, after, line: 1 },
    ]),
  );
  expect(lines("Added")).toEqual(["b".repeat(11_999) + "😀"]);
  fireEvent.click(
    screen.getByRole("button", { name: "Line 1 after: next preview section" }),
  );
  expect(lines("Added")).toEqual(["😀tail"]);
  const change = screen.getByLabelText("Accept change at line 1");
  expect(change).not.toBeChecked();
  expect(screen.queryByRole("button", { name: /^Accept / })).toBeNull();
  fireEvent.click(change);
  fireEvent.click(
    screen.getByRole("button", { name: "Accept 1 selected change" }),
  );
  await screen.findByText("Accepted 1 change.");
  expect(accept).toHaveBeenCalledWith(after);
});

it("withholds acceptance while comparing and ignores a replaced result", async () => {
  const accept = vi.fn(async () => {});
  const view = render(<SourceDiff before="a" after="b" onAccept={accept} />);
  expect(screen.queryByRole("button", { name: /^Accept / })).toBeNull();
  view.rerender(<SourceDiff before="a" after="c" onAccept={accept} />);
  expect(jobs[0].cancel).toHaveBeenCalledOnce();
  await act(async () =>
    jobs[0].finish([
      { id: 0, from: 0, to: 1, before: "a", after: "b", line: 1 },
    ]),
  );
  expect(screen.getByText("Comparing…")).toBeVisible();
  await act(async () =>
    jobs[1].finish([
      { id: 0, from: 0, to: 1, before: "a", after: "c", line: 1 },
    ]),
  );
  const change = screen.getByLabelText("Accept change at line 1");
  expect(change).not.toBeChecked();
  expect(screen.queryByRole("button", { name: /^Accept / })).toBeNull();
  fireEvent.click(change);
  fireEvent.click(
    screen.getByRole("button", { name: "Accept 1 selected change" }),
  );
  await screen.findByText("Accepted 1 change.");
  expect(accept).toHaveBeenCalledWith("c");
  view.unmount();
  expect(jobs[1].cancel).toHaveBeenCalledOnce();
});

it("bounds rendered hunks while preserving choices on other pages", async () => {
  const accept = vi.fn(async () => {});
  render(
    <SourceDiff
      before={"a".repeat(85)}
      after={"b".repeat(85)}
      onAccept={accept}
    />,
  );
  await act(async () =>
    jobs[0].finish(
      Array.from({ length: 85 }, (_, id) => ({
        id,
        from: id,
        to: id + 1,
        before: "a",
        after: "b",
        line: id + 1,
      })),
    ),
  );
  expect(screen.getAllByRole("checkbox")).toHaveLength(40);
  fireEvent.click(screen.getByRole("button", { name: "Select all changes" }));
  fireEvent.click(screen.getByLabelText("Accept change at line 1"));
  fireEvent.click(screen.getByRole("button", { name: "Next changes" }));
  expect(screen.getAllByRole("checkbox")).toHaveLength(40);
  fireEvent.click(screen.getByLabelText("Accept change at line 41"));
  fireEvent.click(screen.getByRole("button", { name: "Next changes" }));
  expect(screen.getAllByRole("checkbox")).toHaveLength(5);
  fireEvent.click(
    screen.getByRole("button", { name: "Accept 83 selected changes" }),
  );
  await screen.findByText("Accepted 83 changes.");
  expect(accept).toHaveBeenCalledWith(
    "a" + "b".repeat(39) + "a" + "b".repeat(44),
  );
});
