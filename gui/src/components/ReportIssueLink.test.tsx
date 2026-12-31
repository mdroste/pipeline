import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ReportIssueLink, { ISSUES_URL } from "./ReportIssueLink";

const { openUrl } = vi.hoisted(() => ({ openUrl: vi.fn() }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: openUrl }));

describe("ReportIssueLink", () => {
  beforeEach(() => {
    openUrl.mockReset();
    openUrl.mockResolvedValue(undefined);
  });

  it("opens the issues page in the browser, without the error text", async () => {
    render(
      <p role="alert">
        Couldn’t read /Users/researcher/private/draft.pdf
        <ReportIssueLink />
      </p>,
    );

    const link = screen.getByRole("link", { name: "Report this" });
    expect(link).toHaveAttribute("href", ISSUES_URL);
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Couldn’t read /Users/researcher/private/draft.pdf",
    );

    await userEvent.click(link);

    expect(openUrl).toHaveBeenCalledTimes(1);
    expect(openUrl).toHaveBeenCalledWith(
      "https://github.com/mdroste/pipeline/issues",
    );
  });

  it("gives the address when the browser cannot be opened", async () => {
    openUrl.mockRejectedValue(new Error("no browser"));
    render(<ReportIssueLink />);

    await userEvent.click(screen.getByRole("link", { name: "Report this" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t open your browser. Go to github.com/mdroste/pipeline/issues.",
    );
  });
});
