import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { confirmDialog } from "../DialogService";
import PangramSettings from "./PangramSettings";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
const open = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/plugin-shell", () => ({ open }));
vi.mock("../DialogService", () => ({ confirmDialog: vi.fn() }));

const off = { connected: false, credits: null };
const on = { connected: true, credits: null };

function answer(commands: Record<string, unknown>) {
  invoke.mockImplementation((command: string) => {
    if (!(command in commands))
      return Promise.reject(new Error("Unexpected command " + command));
    const value = commands[command];
    return value instanceof Error
      ? Promise.reject(value)
      : Promise.resolve(value);
  });
}
const show = () => render(<PangramSettings />);

describe("PangramSettings", () => {
  beforeEach(() => {
    invoke.mockReset();
    open.mockReset().mockResolvedValue(undefined);
    vi.mocked(confirmDialog).mockReset().mockResolvedValue(true);
  });

  it("contacts nobody until a key is saved, then connects and shows the credit", async () => {
    answer({
      pangram_account: off,
      pangram_connect: { connected: true, credits: 12.5 },
    });
    const user = userEvent.setup();
    show();
    await user.click(await screen.findByRole("button", { name: "Connect…" }));
    expect(invoke.mock.calls.map(([command]) => command)).toEqual([
      "pangram_account",
    ]);
    const key = screen.getByLabelText("Pangram API key");
    expect(key).toHaveAttribute("type", "password");
    expect(screen.getByRole("button", { name: "Connect" })).toBeDisabled();
    await user.type(key, " pk-1 {Enter}");
    expect(await screen.findByText("$12.50 left")).toBeVisible();
    expect(invoke).toHaveBeenCalledWith("pangram_connect", { key: "pk-1" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(screen.getByText("Saved · encrypted")).toBeVisible();
    expect(screen.queryByDisplayValue("pk-1")).toBeNull();
  });

  it("keeps the dialog and what was typed when Pangram refuses the key", async () => {
    answer({
      pangram_account: off,
      pangram_connect: new Error("Pangram didn’t accept this key."),
    });
    const user = userEvent.setup();
    show();
    await user.click(await screen.findByRole("button", { name: "Connect…" }));
    await user.type(screen.getByLabelText("Pangram API key"), "wrong{Enter}");
    expect(
      await screen.findByText(/Pangram didn’t accept this key/),
    ).toBeVisible();
    expect(screen.getByLabelText("Pangram API key")).toHaveValue("wrong");
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByText("Saved · encrypted")).toBeNull();
  });

  it("reads the credit of a saved key and says when it can't", async () => {
    answer({
      pangram_account: on,
      pangram_credits: new Error("Couldn’t reach Pangram."),
    });
    const user = userEvent.setup();
    show();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t reach Pangram.",
    );
    expect(screen.getByText("Saved · encrypted")).toBeVisible();
    expect(screen.getByText("Unknown")).toBeVisible();
    answer({
      pangram_account: on,
      pangram_credits: { connected: true, credits: -0.4 },
    });
    await user.click(screen.getByRole("button", { name: "Retry" }));
    expect(await screen.findByText("−$0.40 left")).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
    await user.click(screen.getByRole("button", { name: /Add credits/ }));
    expect(open).toHaveBeenCalledWith("https://www.pangram.com/apikey");
  });

  it("asks before removing the key", async () => {
    answer({
      pangram_account: on,
      pangram_credits: { connected: true, credits: 3 },
      pangram_disconnect: off,
    });
    const user = userEvent.setup();
    show();
    await screen.findByText("$3.00 left");
    vi.mocked(confirmDialog).mockResolvedValueOnce(false);
    await user.click(screen.getByRole("button", { name: "Remove" }));
    expect(invoke).not.toHaveBeenCalledWith("pangram_disconnect");
    expect(screen.getByText("Saved · encrypted")).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(() =>
      expect(screen.queryByText("Saved · encrypted")).toBeNull(),
    );
    expect(screen.getByRole("button", { name: "Connect…" })).toBeVisible();
  });

  it("can still remove a key that no longer decrypts", async () => {
    answer({
      pangram_account: new Error("Couldn’t read the saved Pangram key."),
      pangram_disconnect: off,
    });
    const user = userEvent.setup();
    show();
    await screen.findByRole("alert");
    await user.click(screen.getByRole("button", { name: "Remove" }));
    expect(
      await screen.findByRole("button", { name: "Connect…" }),
    ).toBeVisible();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});
