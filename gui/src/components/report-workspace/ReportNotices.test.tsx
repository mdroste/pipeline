import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { expect, it } from "vitest";
import ReportNotices from "./ReportNotices";
it("opens critical caveats, collapses routine notes, and remembers each report", async () => {
  const { rerender } = render(
    <ReportNotices
      key="a"
      reportKey="a-test"
      critical
      notes={["A reviewer did not complete."]}
    />,
  );
  expect(screen.getByText("A reviewer did not complete.")).toBeVisible();
  const details = screen.getByText(/Report limitations/).closest("details")!;
  details.open = false;
  fireEvent(details, new Event("toggle"));
  await waitFor(() => expect(details).not.toHaveAttribute("open"));
  rerender(
    <ReportNotices key="b" reportKey="b-test" notes={["Tables extracted."]} />,
  );
  expect(screen.getByText("Tables extracted.")).not.toBeVisible();
  rerender(
    <ReportNotices
      key="a"
      reportKey="a-test"
      critical
      notes={["A reviewer did not complete."]}
    />,
  );
  expect(screen.getByText("A reviewer did not complete.")).not.toBeVisible();
});
