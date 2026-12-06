import { BIRD_X, type CharacterSkin } from "./model";
import { roundedRect } from "./paths";

export interface Circle {
  x: number;
  y: number;
  r: number;
}

type Context = CanvasRenderingContext2D;

// Sprite units: the bird is drawn around (BIRD_X, birdY) and scaled by
// BIRD_SCALE. The head sits in front of and above the body, like a bird's.
const BIRD_SCALE = 1.1;
const HEAD_CENTRE = [4, -4.5] as const;
const HEAD_SCALE = 0.88;

// The collision shape traces the drawn outline: head (including hair or
// hood), chest and back. Tail feathers, feet and raised wing tips are left
// out, so brushing a pipe with them is forgiven.
const HIT_CIRCLES: readonly Circle[] = [
  { x: 3.5, y: -5, r: 14.5 },
  { x: -3, y: 8, r: 11.5 },
  { x: -15, y: 7.5, r: 10.5 },
];

const PALETTE = {
  dario: {
    skin: "#f0c09c",
    face: "#3a2119",
    body: "#d97757",
    belly: "#f6dcbc",
    wing: "#c4623f",
    tail: "#b9573d",
    line: "#3a2119",
  },
  sam: {
    skin: "#f2c4a2",
    face: "#2d2622",
    body: "#2a8f8c",
    belly: "#a6d6cb",
    wing: "#1f6f6d",
    tail: "#1f6f6d",
    line: "#14393a",
  },
} as const;

const clamp = (value: number, low: number, high: number) =>
  Math.max(low, Math.min(high, value));

/** Nose up after a flap, nose down while falling. Drawing and collision share it. */
export function tiltFor(velocity: number): number {
  return clamp(velocity / 700, -0.35, 0.65);
}

// The wing pushes down just after a flap and lifts while falling.
const wingAngleFor = (velocity: number) => 0.55 * clamp(velocity / 400, -1, 1);

/** The collision circles in board coordinates, rotated with the sprite. */
export function birdHitCircles(birdY: number, velocity: number): Circle[] {
  const tilt = tiltFor(velocity);
  const cos = Math.cos(tilt);
  const sin = Math.sin(tilt);
  return HIT_CIRCLES.map(({ x, y, r }) => ({
    x: BIRD_X + BIRD_SCALE * (x * cos - y * sin),
    y: birdY + BIRD_SCALE * (x * sin + y * cos),
    r: BIRD_SCALE * r,
  }));
}

function ellipse(
  context: Context,
  x: number,
  y: number,
  rx: number,
  ry: number,
  rotation = 0,
) {
  context.beginPath();
  context.ellipse(x, y, rx, ry, rotation, 0, Math.PI * 2);
}

function circle(context: Context, x: number, y: number, r: number) {
  context.beginPath();
  context.arc(x, y, r, 0, Math.PI * 2);
}

// A wing with three rounded feather lobes; the shoulder is at the origin and
// the wing trails back along −x.
function drawWing(
  context: Context,
  scale: number,
  fill: string,
  line: string,
  angle: number,
) {
  context.save();
  context.rotate(angle);
  context.scale(scale, scale);
  context.beginPath();
  context.moveTo(2, -4);
  context.bezierCurveTo(-4, -10, -13, -10.5, -18, -6);
  context.quadraticCurveTo(-21.5, -1.5, -16.5, -0.5);
  context.quadraticCurveTo(-18, 4, -12.5, 3.2);
  context.quadraticCurveTo(-11.5, 7.2, -6.5, 5.2);
  context.quadraticCurveTo(-2, 5.5, 2, 3);
  context.closePath();
  context.fillStyle = fill;
  context.fill();
  context.strokeStyle = line;
  context.lineWidth = 1.8 / scale;
  context.stroke();
  context.globalAlpha = 0.35;
  context.lineWidth = 1.1 / scale;
  context.beginPath();
  context.moveTo(-6, -4.5);
  context.lineTo(-15, -3);
  context.moveTo(-5, -1);
  context.lineTo(-11.5, 0.8);
  context.stroke();
  context.restore();
}

// White hoodie cords with a dark edge so they hold up against a pale sky.
function drawCords(
  context: Context,
  line: string,
  cords: ReadonlyArray<readonly [number, number, number, number]>,
) {
  context.beginPath();
  for (const [x0, y0, x1, y1] of cords) {
    context.moveTo(x0, y0);
    context.lineTo(x1, y1);
  }
  context.strokeStyle = line;
  context.lineWidth = 2.6;
  context.stroke();
  context.strokeStyle = "#f4f6f8";
  context.lineWidth = 1.3;
  context.stroke();
  for (const [, , x1, y1] of cords) {
    circle(context, x1, y1 + 0.6, 1.3);
    context.fillStyle = line;
    context.fill();
    circle(context, x1, y1 + 0.6, 0.75);
    context.fillStyle = "#f4f6f8";
    context.fill();
  }
}

// Dario: dark curls, two rectangular lenses, open smile. Head radius 15.
function drawDarioFace(context: Context) {
  const { skin, face: line } = PALETTE.dario;
  ellipse(context, -14, 2, 3, 4.2);
  context.fillStyle = skin;
  context.fill();
  context.strokeStyle = line;
  context.lineWidth = 1.6;
  context.stroke();

  circle(context, 0, 0, 15);
  context.fillStyle = skin;
  context.fill();
  context.lineWidth = 1.8;
  context.stroke();

  // A wavy hairline inside the head, with curls around the crown.
  context.save();
  circle(context, 0, 0, 15);
  context.clip();
  context.beginPath();
  context.moveTo(-16, -3);
  context.quadraticCurveTo(-11, -10, -5, -7.5);
  context.quadraticCurveTo(0, -11, 5, -8.5);
  context.quadraticCurveTo(10, -11, 16, -6);
  context.lineTo(16, -20);
  context.lineTo(-16, -20);
  context.closePath();
  context.fillStyle = "#2a1d19";
  context.fill();
  context.restore();
  context.fillStyle = "#2a1d19";
  for (const degrees of [172, 194, 216, 238, 260, 282, 304, 326]) {
    const angle = (degrees * Math.PI) / 180;
    const radius = degrees < 190 ? 4 : 4.7;
    circle(context, Math.cos(angle) * 13.8, Math.sin(angle) * 13.8, radius);
    context.fill();
  }
  context.strokeStyle = "#5a463d";
  context.lineWidth = 1;
  context.beginPath();
  for (const degrees of [216, 260, 304]) {
    const angle = (degrees * Math.PI) / 180;
    const x = Math.cos(angle) * 13.8;
    const y = Math.sin(angle) * 13.8;
    context.moveTo(x - 2.2, y - 0.6);
    context.quadraticCurveTo(x, y - 3, x + 2.2, y - 0.6);
  }
  context.stroke();

  for (const x of [-3.5, 6.5]) {
    ellipse(context, x, -0.8, 2.5, 2.6);
    context.fillStyle = "#ffffff";
    context.fill();
    circle(context, x + 0.5, -0.8, 1.7);
    context.fillStyle = "#6b4a33";
    context.fill();
    circle(context, x + 0.5, -0.8, 0.8);
    context.fillStyle = "#1b1410";
    context.fill();
    circle(context, x + 1.1, -1.5, 0.5);
    context.fillStyle = "#ffffff";
    context.fill();
  }
  context.strokeStyle = "#1c1f24";
  context.lineWidth = 1.6;
  roundedRect(context, -7.8, -4.6, 8.6, 7.4, 2);
  context.stroke();
  roundedRect(context, 2.2, -4.6, 8.6, 7.4, 2);
  context.stroke();
  context.beginPath();
  context.moveTo(0.8, -1.8);
  context.lineTo(2.2, -1.8);
  context.moveTo(-7.8, -2);
  context.lineTo(-13, -1);
  context.stroke();

  context.strokeStyle = "#b9835f";
  context.lineWidth = 1.1;
  context.beginPath();
  context.moveTo(2.2, 2);
  context.quadraticCurveTo(3.8, 4.3, 2.3, 4.8);
  context.stroke();
  context.fillStyle = "rgba(233, 150, 122, 0.45)";
  ellipse(context, -8.6, 4.4, 2.4, 1.6);
  context.fill();
  ellipse(context, 11, 4.4, 2.2, 1.5);
  context.fill();
  context.beginPath();
  context.moveTo(-2.4, 7);
  context.lineTo(7, 7);
  context.quadraticCurveTo(2.3, 11.8, -2.4, 7);
  context.closePath();
  context.fillStyle = "#fff8ee";
  context.fill();
  context.strokeStyle = "#8a4a3c";
  context.lineWidth = 1.2;
  context.stroke();
}

// Sam: grey hood in three-quarter view (deep fabric behind the head, a thin
// rim in front), side-swept fringe, closed smile.
function drawSamFace(context: Context) {
  const { skin, face: line } = PALETTE.sam;
  ellipse(context, -1.5, -0.5, 17.5, 17.5);
  context.fillStyle = "#8d959e";
  context.fill();
  context.strokeStyle = line;
  context.lineWidth = 1.8;
  context.stroke();
  context.strokeStyle = "#6f7780";
  context.lineWidth = 1.2;
  context.beginPath();
  context.moveTo(-6, -16);
  context.quadraticCurveTo(-14, -3, -8.5, 14);
  context.stroke();
  ellipse(context, 2.6, 1.2, 12.6, 14);
  context.fillStyle = "#4f565e";
  context.fill();
  const faceOpening = () => ellipse(context, 3.2, 1.8, 11.6, 13);
  faceOpening();
  context.fillStyle = skin;
  context.fill();

  drawCords(context, line, [
    [1, 15, 0.5, 21.5],
    [6.5, 15, 7, 21.2],
  ]);

  context.save();
  faceOpening();
  context.clip();
  context.beginPath();
  context.moveTo(-10, 1);
  context.quadraticCurveTo(-4, -7.5, 6, -5.5);
  context.quadraticCurveTo(11, -4.5, 16, -7);
  context.lineTo(16, -14);
  context.lineTo(-10, -14);
  context.closePath();
  context.fillStyle = "#5b4736";
  context.fill();
  context.strokeStyle = "#7a6249";
  context.lineWidth = 1;
  context.beginPath();
  context.moveTo(-1, -8);
  context.quadraticCurveTo(6, -10, 13, -7);
  context.stroke();
  context.restore();

  for (const x of [1, 9]) {
    ellipse(context, x, 1.6, 2.3, 2.4);
    context.fillStyle = "#ffffff";
    context.fill();
    circle(context, x + 0.5, 1.6, 1.55);
    context.fillStyle = "#5f8296";
    context.fill();
    circle(context, x + 0.5, 1.6, 0.72);
    context.fillStyle = "#1d262c";
    context.fill();
    circle(context, x + 1, 1, 0.45);
    context.fillStyle = "#ffffff";
    context.fill();
  }
  context.strokeStyle = "#46352b";
  context.lineWidth = 1.2;
  context.beginPath();
  context.moveTo(-1.4, -1.8);
  context.quadraticCurveTo(1, -3.1, 3.4, -2.2);
  context.moveTo(6.8, -2.2);
  context.quadraticCurveTo(9.2, -3.3, 11.6, -2);
  context.stroke();

  context.strokeStyle = "#b9835f";
  context.lineWidth = 1.1;
  context.beginPath();
  context.moveTo(5.6, 3.6);
  context.quadraticCurveTo(7.1, 5.8, 5.6, 6.3);
  context.stroke();
  context.fillStyle = "rgba(233, 150, 122, 0.4)";
  ellipse(context, -2.8, 6.4, 2, 1.4);
  context.fill();
  ellipse(context, 12.4, 6.2, 1.6, 1.3);
  context.fill();
  context.strokeStyle = "#8a4a3c";
  context.lineWidth = 1.4;
  context.beginPath();
  context.moveTo(2.6, 9.6);
  context.quadraticCurveTo(5.8, 12, 9.2, 9.4);
  context.stroke();
}

/**
 * The pilot as a bird: their face where a bird's head goes, on an egg-shaped
 * body with a belly, a flapping wing, a fanned tail and tucked feet.
 */
export function drawCharacter(
  context: Context,
  y: number,
  velocity: number,
  skin: CharacterSkin,
) {
  const colors = PALETTE[skin];
  context.save();
  context.translate(BIRD_X, y);
  context.rotate(tiltFor(velocity));
  context.scale(BIRD_SCALE, BIRD_SCALE);
  context.lineJoin = "round";
  context.lineCap = "round";
  context.strokeStyle = colors.line;
  context.lineWidth = 2;

  // Tail: three long feathers fanned behind the body, the middle one on top.
  for (const [angle, length] of [
    [-0.38, 12],
    [0.34, 11],
    [0, 14],
  ] as const) {
    context.save();
    context.translate(-23, 5);
    context.rotate(angle);
    context.beginPath();
    context.moveTo(2, -3.4);
    context.quadraticCurveTo(-length * 0.55, -5.2, -length, 0);
    context.quadraticCurveTo(-length * 0.55, 5.2, 2, 3.4);
    context.closePath();
    context.fillStyle = colors.tail;
    context.fill();
    context.stroke();
    context.restore();
  }

  // Feet tucked under the belly, trailing back in flight.
  context.beginPath();
  for (const [x0, y0, x1, y1] of [
    [-7, 16, -12.5, 23.5],
    [-2, 17, -7, 25],
  ] as const) {
    context.moveTo(x0, y0);
    context.lineTo(x1, y1);
    context.lineTo(x1 - 3, y1 + 0.5);
    context.moveTo(x1, y1);
    context.lineTo(x1 - 1.5, y1 + 2.6);
  }
  context.strokeStyle = colors.line;
  context.lineWidth = 3.2;
  context.stroke();
  context.strokeStyle = "#e9972f";
  context.lineWidth = 1.5;
  context.stroke();

  // Body: an egg, fuller at the chest, under and behind the head.
  const body = () => ellipse(context, -6, 7, 19, 13, -0.12);
  body();
  context.fillStyle = colors.body;
  context.fill();
  context.save();
  body();
  context.clip();
  ellipse(context, 2, 13.5, 12.5, 7.2, -0.2);
  context.fillStyle = colors.belly;
  context.fill();
  context.restore();
  body();
  context.strokeStyle = colors.line;
  context.lineWidth = 2;
  context.stroke();

  context.save();
  context.translate(-5, 5);
  drawWing(context, 0.95, colors.wing, colors.line, wingAngleFor(velocity));
  context.restore();

  const [headX, headY] = HEAD_CENTRE;
  if (skin === "dario") {
    // A feather ruff where the head joins the body.
    context.lineWidth = 1.6;
    context.strokeStyle = colors.line;
    for (const degrees of [175, 150, 125, 100, 75]) {
      const angle = (degrees * Math.PI) / 180;
      circle(
        context,
        headX + Math.cos(angle) * 11.5,
        headY + Math.sin(angle) * 11.5,
        4.2,
      );
      context.fillStyle = "#e58b63";
      context.fill();
      context.stroke();
    }
  }

  context.save();
  context.translate(headX, headY);
  context.scale(HEAD_SCALE, HEAD_SCALE);
  if (skin === "dario") drawDarioFace(context);
  else drawSamFace(context);
  context.restore();

  context.restore();
}
