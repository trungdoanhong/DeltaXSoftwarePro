// Shared geometry of the virtual camera and the two D600 training batches.
export const feederPoses = [[-56, 20, 25], [0, -10, -40], [54, 14, 80]] as const;

export const SCENE = {
  width: 800,
  height: 600,
  mmPerPx: 0.25,
  /** How far the camera is turned, degrees. */
  turn: 2,
  /** Robot position under the middle of the picture, mm. */
  centre: [6, -4] as [number, number],
  table: [58, 60, 64] as [number, number, number],
  tool: [250, 204, 21] as [number, number, number],
};

const rad = (degrees: number) => (degrees * Math.PI) / 180;

/** Pixel of a robot position. */
export function toPixel(x: number, y: number): [number, number] {
  const [dx, dy] = [x - SCENE.centre[0], y - SCENE.centre[1]];
  const [c, s] = [Math.cos(rad(SCENE.turn)), Math.sin(rad(SCENE.turn))];
  const [a, b] = [dx * c + dy * s, -dx * s + dy * c];
  return [a / SCENE.mmPerPx + SCENE.width / 2, -b / SCENE.mmPerPx + SCENE.height / 2];
}

/** Robot position (mm) of a pixel. */
export function toRobot(u: number, v: number): [number, number] {
  const a = (u - SCENE.width / 2) * SCENE.mmPerPx;
  const b = -(v - SCENE.height / 2) * SCENE.mmPerPx;
  const [c, s] = [Math.cos(rad(SCENE.turn)), Math.sin(rad(SCENE.turn))];
  return [a * c - b * s + SCENE.centre[0], a * s + b * c + SCENE.centre[1]];
}
