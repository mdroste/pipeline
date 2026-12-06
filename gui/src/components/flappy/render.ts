import { drawCharacter } from "./character";
import { drawHud } from "./hud";
import {
  WIDTH,
  HEIGHT,
  GROUND_Y,
  PIPE_WIDTH,
  PIPE_GAP,
  PIPE_LIP_HEIGHT,
  PIPE_LIP_OVERHANG,
  type CharacterSkin,
  type GameStatus,
  type Pipe,
  type World,
} from "./model";
import { drawSanFranciscoBackground, drawGround } from "./scenery";

function drawPipe(context: CanvasRenderingContext2D, pipe: Pipe) {
  const gapTop = pipe.gapY - PIPE_GAP / 2;
  const gapBottom = pipe.gapY + PIPE_GAP / 2;

  const enamel = context.createLinearGradient(
    pipe.x,
    0,
    pipe.x + PIPE_WIDTH,
    0,
  );
  enamel.addColorStop(0, "#347763");
  enamel.addColorStop(0.23, "#72b894");
  enamel.addColorStop(0.45, "#4a9879");
  enamel.addColorStop(1, "#25624f");
  context.save();
  for (const [y, height, lipY] of [
    [0, gapTop, gapTop - PIPE_LIP_HEIGHT],
    [gapBottom, GROUND_Y - gapBottom, gapBottom],
  ]) {
    context.fillStyle = "#224e40";
    context.fillRect(pipe.x, y, PIPE_WIDTH, height);
    context.fillStyle = enamel;
    context.fillRect(pipe.x + 2, y, PIPE_WIDTH - 4, height);
    context.fillStyle = "rgba(213, 242, 192, 0.55)";
    context.fillRect(pipe.x + 9, y, 3, height);
    context.fillStyle = "#224e40";
    // The lip is solid in collision.ts too, so it shares these sizes.
    context.fillRect(
      pipe.x - PIPE_LIP_OVERHANG,
      lipY,
      PIPE_WIDTH + 2 * PIPE_LIP_OVERHANG,
      PIPE_LIP_HEIGHT,
    );
    context.fillStyle = enamel;
    context.fillRect(pipe.x - 3, lipY + 2, PIPE_WIDTH + 6, 13);
    context.fillStyle = "#a3d0a2";
    context.fillRect(pipe.x - 2, lipY + 2, PIPE_WIDTH + 4, 2);
    context.fillStyle = "#306550";
    context.fillRect(pipe.x - 2, lipY + 13, PIPE_WIDTH + 4, 2);
  }
  context.restore();
}

export function drawWorld(
  context: CanvasRenderingContext2D,
  world: World,
  skin: CharacterSkin,
  status: GameStatus,
) {
  context.clearRect(0, 0, WIDTH, HEIGHT);
  drawSanFranciscoBackground(context, world.scroll);

  world.pipes.forEach((pipe) => drawPipe(context, pipe));
  drawCharacter(context, world.birdY, world.velocity, skin);

  drawGround(context, world.scroll);
  drawHud(context, world, status);
}
