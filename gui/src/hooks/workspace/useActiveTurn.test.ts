import { act, renderHook } from "@testing-library/react";
import { expect, it } from "vitest";
import { hostTurn } from "../../test/activeTurnFixture";
import { useActiveTurn } from "./useActiveTurn";

it("reuses unchanged host snapshots but applies every change in order and identity", async () => {
  const a = hostTurn();
  const b = hostTurn({ sessionId: "B", epoch: 2 });
  let host = [a, b];
  const { result } = renderHook(() =>
    useActiveTurn(async () => host.map((turn) => ({ ...turn }))),
  );
  const read = () =>
    act(async () => {
      await result.current.refreshActiveTurn();
    });
  await read();
  const initial = result.current.activeTurns;
  await read();
  expect(result.current.activeTurns).toBe(initial);
  host = [b, a];
  await read();
  expect(result.current.activeTurns).toEqual(host);
  host = [b, { ...a, epoch: 3, title: "Renamed" }];
  await read();
  expect(result.current.activeTurns).toEqual(host);
  host = [];
  await read();
  const empty = result.current.activeTurns;
  expect(empty).toEqual([]);
  await read();
  expect(result.current.activeTurns).toBe(empty);
});
