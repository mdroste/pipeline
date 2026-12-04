import { beforeEach, expect, it, vi } from "vitest";
import { readPendingRequests } from "./pendingRequests";
import type { WorkbenchEvent } from "../../lib/workbench/runtimeTypes";

const pendingRequests = vi.hoisted(() => vi.fn());
vi.mock("../../lib/workbench/runtimeClient", () => ({
  runtimeClient: { pendingRequests },
}));

const request = (requestId: number) =>
  ({ epoch: 1, kind: "serverRequest", requestId }) as WorkbenchEvent;

beforeEach(() => pendingRequests.mockReset());

it("applies a read that no request event raced", async () => {
  const events = { current: 0 };
  const setRequests = vi.fn();
  pendingRequests.mockResolvedValue([request(1)]);
  await expect(readPendingRequests(events, setRequests)).resolves.toEqual([
    request(1),
  ]);
  expect(setRequests).toHaveBeenCalledWith([request(1)]);
});

it("reads again when an approval arrives during the read", async () => {
  const events = { current: 0 };
  const setRequests = vi.fn();
  pendingRequests
    .mockImplementationOnce(async () => {
      // The event lands after the host took its snapshot.
      events.current += 1;
      return [];
    })
    .mockResolvedValueOnce([request(2)]);
  await readPendingRequests(events, setRequests);
  expect(pendingRequests).toHaveBeenCalledTimes(2);
  expect(setRequests).toHaveBeenCalledTimes(1);
  expect(setRequests).toHaveBeenCalledWith([request(2)]);
});

it("leaves the list to the events when they keep arriving", async () => {
  const events = { current: 0 };
  const setRequests = vi.fn();
  pendingRequests.mockImplementation(async () => {
    events.current += 1;
    return [];
  });
  await readPendingRequests(events, setRequests);
  expect(pendingRequests).toHaveBeenCalledTimes(3);
  expect(setRequests).not.toHaveBeenCalled();
});

it("applies nothing once the reader has gone", async () => {
  const setRequests = vi.fn();
  pendingRequests.mockResolvedValue([request(3)]);
  await readPendingRequests({ current: 0 }, setRequests, () => false);
  expect(setRequests).not.toHaveBeenCalled();
});
