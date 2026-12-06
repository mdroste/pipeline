import { birdHitCircles, type Circle } from "./character";
import {
  GROUND_Y,
  PIPE_GAP,
  PIPE_LIP_HEIGHT,
  PIPE_LIP_OVERHANG,
  PIPE_WIDTH,
  type Pipe,
  type World,
} from "./model";

export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** The solid parts of a pipe pair as drawn: both columns and both lips. */
export function pipeRects(pipe: Pipe): Rect[] {
  const gapTop = pipe.gapY - PIPE_GAP / 2;
  const gapBottom = pipe.gapY + PIPE_GAP / 2;
  const left = pipe.x;
  const right = pipe.x + PIPE_WIDTH;
  const lipLeft = left - PIPE_LIP_OVERHANG;
  const lipRight = right + PIPE_LIP_OVERHANG;
  return [
    { left, right, top: Number.NEGATIVE_INFINITY, bottom: gapTop },
    {
      left: lipLeft,
      right: lipRight,
      top: gapTop - PIPE_LIP_HEIGHT,
      bottom: gapTop,
    },
    { left, right, top: gapBottom, bottom: GROUND_Y },
    {
      left: lipLeft,
      right: lipRight,
      top: gapBottom,
      bottom: gapBottom + PIPE_LIP_HEIGHT,
    },
  ];
}

export function circleHitsRect(circle: Circle, rect: Rect): boolean {
  const dx = circle.x - Math.max(rect.left, Math.min(circle.x, rect.right));
  const dy = circle.y - Math.max(rect.top, Math.min(circle.y, rect.bottom));
  return dx * dx + dy * dy < circle.r * circle.r;
}

/** Whether the bird, as drawn at its current tilt, touches the sky, ground or a pipe. */
export function collides(world: World): boolean {
  const circles = birdHitCircles(world.birdY, world.velocity);
  if (circles.some(({ y, r }) => y - r <= 0 || y + r >= GROUND_Y)) {
    return true;
  }
  return world.pipes.some((pipe) => {
    const rects = pipeRects(pipe);
    return circles.some((circle) =>
      rects.some((rect) => circleHitsRect(circle, rect)),
    );
  });
}
