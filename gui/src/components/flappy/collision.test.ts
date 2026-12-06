import { describe, expect, it } from "vitest";
import { birdHitCircles } from "./character";
import { collides } from "./collision";
import { PIPE_GAP, type Pipe, type World } from "./model";

function world(birdY: number, pipes: Pipe[] = [], velocity = 0): World {
  return {
    birdY,
    velocity,
    pipes,
    spawnIn: 1,
    lastTime: 0,
    score: 0,
    scroll: 0,
  };
}

const pipeWithGapTop = (x: number, gapTop: number): Pipe => ({
  x,
  gapY: gapTop + PIPE_GAP / 2,
  counted: false,
});

describe("flappy collision", () => {
  it("lets the bird fly through an open gap", () => {
    expect(collides(world(180, [pipeWithGapTop(90, 122)]))).toBe(false);
  });

  it("counts the hair and hood above the old circle", () => {
    // The old radius-15 circle stopped at y=165; the head now reaches ~158.5.
    expect(collides(world(180, [pipeWithGapTop(90, 160)]))).toBe(true);
    expect(collides(world(180, [pipeWithGapTop(90, 157)]))).toBe(false);
  });

  it("treats the pipe lip as solid", () => {
    // The face reaches x≈127.8: the lip (5 px overhang) touches it at x=130,
    // the column alone does not, and at x=135 neither does.
    expect(collides(world(180, [pipeWithGapTop(130, 180)]))).toBe(true);
    expect(collides(world(180, [pipeWithGapTop(135, 180)]))).toBe(false);
  });

  it("forgives tail feathers brushing a pipe the bird is leaving", () => {
    // The tail tip is drawn at x≈67; this pipe and lip end at x=75.
    expect(collides(world(180, [pipeWithGapTop(12, 200)]))).toBe(false);
  });

  it("stops at the top of the sky and at the ground", () => {
    expect(collides(world(20))).toBe(true);
    expect(collides(world(23))).toBe(false);
    expect(collides(world(309))).toBe(true);
    expect(collides(world(307))).toBe(false);
  });

  it("tilts the hitbox with the sprite", () => {
    const [levelHead] = birdHitCircles(180, 0);
    const [divingHead] = birdHitCircles(180, 455);
    expect(divingHead.r).toBe(levelHead.r);
    expect(divingHead.x).toBeGreaterThan(levelHead.x);
    expect(divingHead.y).toBeGreaterThan(levelHead.y);
  });
});
