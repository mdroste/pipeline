import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import CommandReview, { rememberApproval } from "./CommandReview";
import type { HostExecutionPreview } from "../lib/projectTypes";

const preview: HostExecutionPreview = {
  profileId: "profile",
  fingerprint: "print",
  command: ["/bin/zsh", "-lic", "stata -q -b do main.do"],
  cwd: "/project/code",
  inputs: { files: [{ path: "main.do", contentHash: "before" }] },
  launch: { executable: "/bin/zsh" },
  outputs: ["results/table1.tex"],
  authorized: false,
  boundary: "It may read or write other files or use the network.",
};

it("shows what an approval would run without opening Details", () => {
  render(
    <CommandReview preview={preview} target="Run · Estimate" timeout={900} />,
  );
  for (const fact of [
    '/bin/zsh -lic "stata -q -b do main.do"',
    "/project/code",
    "main.do",
    "results/table1.tex",
    "900 seconds",
    preview.boundary,
    "Not approved in its current form.",
  ])
    expect(screen.getByText(fact).closest("details")).toBeNull();
  // A long command is shown whole, with no part left to scroll to.
  expect(screen.getByLabelText("Command")).not.toHaveClass("overflow-auto");
});

it("names what changed since the last approval", () => {
  rememberApproval({ ...preview, profileId: "seen", authorized: true });
  const changed = {
    ...preview,
    profileId: "seen",
    inputs: { files: [{ path: "main.do", contentHash: "after" }] },
    outputs: [],
  };
  render(<CommandReview preview={changed} target="Run · Estimate" />);
  expect(
    screen.getByText(
      "Changed since you last approved: input files, expected outputs.",
    ),
  ).toBeInTheDocument();
});
