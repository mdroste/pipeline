import { describe, expect, it } from "vitest";
import { birdHitCircles } from "./character";
import { circleHitsRect } from "./collision";
import { gameOverCardRect } from "./hud";
import { FLAP_VELOCITY, GROUND_Y } from "./model";

describe("flappy HUD", () => {
  it("never puts the game-over card over the bird, wherever it crashed", () => {
    for (let birdY = 20; birdY <= GROUND_Y - 20; birdY += 1) {
      const card = gameOverCardRect(birdY);
      expect(card.top).toBeGreaterThanOrEqual(0);
      expect(card.bottom).toBeLessThanOrEqual(GROUND_Y);
      for (const velocity of [FLAP_VELOCITY, 0, 300, 455]) {
        const covered = birdHitCircles(birdY, velocity).some((circle) =>
          // Pad the circles to cover outlines, hair and tucked feet too.
          circleHitsRect({ ...circle, r: circle.r + 4 }, card),
        );
        expect(covered, `birdY ${birdY}, velocity ${velocity}`).toBe(false);
      }
    }
  });
});
