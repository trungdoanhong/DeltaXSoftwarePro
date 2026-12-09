// Names of the taught points in the 3D view: where several points are close on screen (bins
// side by side, a point above another), their names would print over one another. The first
// name of a crowd stays, the others hide until the view turns so they have room. OWNER: ui-core.

/** A name's box on screen, px from the top left. */
export interface LabelBox {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** Room kept between two names, px. */
const GAP = 2;

/** Which boxes to show, in order: each one that does not cover one already shown. */
export function visibleLabels(boxes: (LabelBox | null)[]): boolean[] {
  const shown: LabelBox[] = [];
  return boxes.map((box) => {
    if (!box) return false;
    const covers = shown.some(
      (s) => box.x < s.x + s.width + GAP && s.x < box.x + box.width + GAP && box.y < s.y + s.height + GAP && s.y < box.y + box.height + GAP,
    );
    if (covers) return false;
    shown.push(box);
    return true;
  });
}
