import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { expect, it } from "vitest";
import ActivityTray from "../nav-rail/ActivityTray";
import { BannerSlotProvider, useBannerTurn } from "./bannerSlot";

function TestBanner({
  id,
  priority,
  label,
}: {
  id: string;
  priority: number;
  label: string;
}) {
  const shown = useBannerTurn(id, { priority, label });
  return shown ? <div role="status">{label}</div> : null;
}

it("shows only the most urgent banner and lists the rest in Activity", async () => {
  const user = userEvent.setup();
  render(
    <BannerSlotProvider>
      <TestBanner id="update" priority={10} label="Update available" />
      <TestBanner id="limit" priority={90} label="Model usage limit reached" />
      <ActivityTray
        runs={[]}
        runLimit={1}
        activeRunKey={null}
        unseenRuns={new Set()}
        workspaceActive={false}
        workspaceAttention={false}
        tasksAttention={false}
      />
    </BannerSlotProvider>,
  );
  expect(await screen.findByText("Model usage limit reached")).toBeVisible();
  expect(screen.queryByText("Update available")).toBeNull();

  await user.click(screen.getByRole("button", { name: /^Activity/ }));
  await user.click(screen.getByRole("button", { name: "Update available" }));
  expect(await screen.findByText("Update available")).toBeVisible();
  expect(screen.queryByText("Model usage limit reached")).toBeNull();
});

it("draws every banner outside the shell, as in a banner's own tests", () => {
  render(<TestBanner id="update" priority={10} label="Update available" />);
  expect(screen.getByText("Update available")).toBeVisible();
});
