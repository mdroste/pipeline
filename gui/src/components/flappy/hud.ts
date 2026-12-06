import type { Rect } from "./collision";
import { GROUND_Y, WIDTH, type GameStatus, type World } from "./model";
import { roundedRect } from "./paths";
import { verdictFor } from "./verdict";

type Context = CanvasRenderingContext2D;

const FALLBACK_FONT = "system-ui, sans-serif";
const INK = "#14252b";
const CARD_FILL = "rgba(15, 26, 31, 0.88)";
const MUTED = "#c3d2cf";

const CARD_WIDTH = 260;
const CARD_X = (WIDTH - CARD_WIDTH) / 2;
const READY_CARD: Rect = {
  left: CARD_X,
  top: 56,
  right: CARD_X + CARD_WIDTH,
  bottom: 140,
};
const OVER_CARD_HEIGHT = 110;
// The bird's art reaches about 25 px above and 28 px below birdY. The
// game-over card takes whichever half of the board the bird is not in.
const OVER_CARD_TOP_ABOVE = 16;
const OVER_CARD_TOP_BELOW = GROUND_Y - 10 - OVER_CARD_HEIGHT;
const OVER_CARD_SWITCH_Y = 166;

const fontFamilies = new WeakMap<HTMLCanvasElement, string>();

// The app's interface font is a user preference; read it from the canvas.
function fontFamily(context: Context): string {
  const canvas = context.canvas;
  if (
    typeof HTMLCanvasElement === "undefined" ||
    !(canvas instanceof HTMLCanvasElement)
  ) {
    return FALLBACK_FONT;
  }
  let family = fontFamilies.get(canvas);
  if (!family) {
    family = getComputedStyle(canvas).fontFamily || FALLBACK_FONT;
    fontFamilies.set(canvas, family);
  }
  return family;
}

/** Where the game-over card goes for a bird that crashed at birdY. */
export function gameOverCardRect(birdY: number): Rect {
  const top =
    birdY >= OVER_CARD_SWITCH_Y ? OVER_CARD_TOP_ABOVE : OVER_CARD_TOP_BELOW;
  return {
    left: CARD_X,
    top,
    right: CARD_X + CARD_WIDTH,
    bottom: top + OVER_CARD_HEIGHT,
  };
}

function drawCard(context: Context, rect: Rect) {
  const width = rect.right - rect.left;
  const height = rect.bottom - rect.top;
  context.save();
  context.shadowColor = "rgba(8, 20, 24, 0.3)";
  context.shadowBlur = 16;
  context.shadowOffsetY = 4;
  roundedRect(context, rect.left, rect.top, width, height, 12);
  context.fillStyle = CARD_FILL;
  context.fill();
  context.restore();
  roundedRect(
    context,
    rect.left + 0.5,
    rect.top + 0.5,
    width - 1,
    height - 1,
    11.5,
  );
  context.strokeStyle = "rgba(255, 255, 255, 0.14)";
  context.lineWidth = 1;
  context.stroke();
}

// "[Space] [↑] or click to flap", centred on (centreX, centreY).
function drawKeyHint(
  context: Context,
  family: string,
  keys: readonly string[],
  rest: string,
  centreX: number,
  centreY: number,
) {
  const keyFont = `600 12px ${family}`;
  const restFont = `500 13px ${family}`;
  const gap = 6;
  context.save();
  context.textBaseline = "middle";
  context.font = keyFont;
  const keyWidths = keys.map((key) =>
    Math.max(22, context.measureText(key).width + 14),
  );
  context.font = restFont;
  const restWidth = context.measureText(rest).width;
  const total =
    keyWidths.reduce((sum, width) => sum + width + gap, 0) + restWidth;

  let x = centreX - total / 2;
  keys.forEach((key, index) => {
    const width = keyWidths[index];
    roundedRect(context, x, centreY - 10, width, 20, 5);
    context.fillStyle = "rgba(255, 255, 255, 0.12)";
    context.fill();
    context.strokeStyle = "rgba(255, 255, 255, 0.32)";
    context.lineWidth = 1;
    context.stroke();
    context.font = keyFont;
    context.textAlign = "center";
    context.fillStyle = "#ffffff";
    context.fillText(key, x + width / 2, centreY + 0.5);
    x += width + gap;
  });
  context.font = restFont;
  context.textAlign = "left";
  context.fillStyle = MUTED;
  context.fillText(rest, x, centreY + 0.5);
  context.restore();
}

// White numerals with a thick dark outline read over sky, cloud, sun and pipe.
function drawScore(context: Context, family: string, score: number) {
  const text = String(score);
  context.save();
  context.font = `800 40px ${family}`;
  context.textAlign = "center";
  context.textBaseline = "alphabetic";
  context.lineJoin = "round";
  context.lineWidth = 7;
  context.strokeStyle = INK;
  context.shadowColor = "rgba(8, 20, 24, 0.25)";
  context.shadowOffsetY = 2;
  context.strokeText(text, WIDTH / 2, 56);
  context.shadowColor = "transparent";
  context.fillStyle = "#ffffff";
  context.fillText(text, WIDTH / 2, 56);
  context.restore();
}

function drawReadyCard(context: Context, family: string) {
  drawCard(context, READY_CARD);
  context.save();
  context.textAlign = "center";
  context.fillStyle = "#ffffff";
  context.font = `700 20px ${family}`;
  context.fillText("READY TO REVIEW?", WIDTH / 2, READY_CARD.top + 35);
  context.restore();
  drawKeyHint(
    context,
    family,
    ["Space", "↑"],
    "or click to flap",
    WIDTH / 2,
    READY_CARD.top + 60,
  );
}

function drawGameOverCard(context: Context, family: string, world: World) {
  const card = gameOverCardRect(world.birdY);
  drawCard(context, card);
  context.save();
  context.textAlign = "center";
  const verdict = verdictFor(world.score);
  const title = verdict.label.toUpperCase();
  // Wider interface fonts get a smaller size rather than overrunning the card.
  context.font = `700 18px ${family}`;
  const titleWidth = context.measureText(title).width;
  const maxTitleWidth = CARD_WIDTH - 32;
  if (titleWidth > maxTitleWidth) {
    const size = Math.floor((18 * maxTitleWidth) / titleWidth);
    context.font = `700 ${size}px ${family}`;
  }
  context.fillStyle = verdict.colour;
  context.fillText(title, WIDTH / 2, card.top + 30);

  // "Score 12" on one baseline: a quiet label and a large number.
  const label = "Score";
  const value = String(world.score);
  const labelFont = `600 14px ${family}`;
  const valueFont = `800 30px ${family}`;
  context.font = labelFont;
  const labelWidth = context.measureText(label).width;
  context.font = valueFont;
  const valueWidth = context.measureText(value).width;
  const spacing = 8;
  const start = WIDTH / 2 - (labelWidth + spacing + valueWidth) / 2;
  const baseline = card.top + 68;
  context.textAlign = "left";
  context.font = labelFont;
  context.fillStyle = MUTED;
  context.fillText(label, start, baseline);
  context.font = valueFont;
  context.fillStyle = "#ffffff";
  context.fillText(value, start + labelWidth + spacing, baseline);
  context.restore();

  drawKeyHint(
    context,
    family,
    ["Space"],
    "or click to retry",
    WIDTH / 2,
    card.top + 92,
  );
}

/** Score while playing; a status card before the first flap and after a crash. */
export function drawHud(context: Context, world: World, status: GameStatus) {
  const family = fontFamily(context);
  if (status === "playing") drawScore(context, family, world.score);
  else if (status === "ready") drawReadyCard(context, family);
  else drawGameOverCard(context, family, world);
}
