import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it, vi } from "vitest";
import { router } from "../../lib/router";
import { ReportRevisions, ReportRevisionsButton } from "./ReportRevisions";

vi.mock("../../hooks/useRevisionList", () => ({
  default: () => ({
    data: { workspaceId: "labor" },
    busy: false,
    items: [
      {
        issue: {
          title: "Missing mechanism",
          status: "open",
          decision_updated: "2026-12-11T00:00:00Z",
          occurrences: [{ run_id: "r1", issue_id: "f1" }],
        },
      },
    ],
  }),
}));

it("keeps Automate follow-up in the Revisions menu of a project’s report", async () => {
  const user = userEvent.setup();
  render(
    <ReportRevisions runId="r1">
      <ReportRevisionsButton automatePath="/papers/networks.pdf" />
    </ReportRevisions>,
  );
  await user.click(screen.getByRole("button", { name: /^Revisions/ }));
  expect(
    screen.getByRole("menuitem", { name: /Open project revision list/ }),
  ).toBeVisible();
  await user.click(
    screen.getByRole("menuitem", { name: /Automate follow-up/ }),
  );
  expect(router.route).toEqual({
    page: "tasks",
    automatePath: "/papers/networks.pdf",
  });
});
