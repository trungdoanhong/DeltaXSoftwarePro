// Real core replays only. An unsupported board pair must never return a
// plausible measurement for a different pair. Live starts at the straight pose.
import { maxSquare, spec } from "../../../../../shared/vision/boards";
import type { Api } from "../../../commands";
import type { HomeObservation, HomeSquares, HomeView } from "../../../types";
import { db, fail } from "../../state";

function checkSimulator(id: string, squares: HomeSquares) {
  const d = db.devices.get(id);
  if (d?.connection !== "connected" || d.config.profile !== "elbot" ||
      d.config.link.type !== "simulated" || d.config.link.model !== "elbot") {
    fail("invalidArgument", "Select a connected simulated Elbot.");
  }
  for (const board of ["base", "wrist"] as const) {
    const size = squares[board];
    if (!Number.isInteger(size) || size < spec.minSquare || size > spec.maxSquare[board]) {
      fail("invalidArgument", "Board size outside the simulated mount limits.");
    }
  }
}

// Recorded by the core test vision_home_recovery, which also compares them on every run.
export async function replay(view: HomeView, squares: HomeSquares) {
  const normal = squares.base === spec.maxSquare.base && squares.wrist === spec.maxSquare.wrist;
  const small = squares.base === maxSquare("base", "A4") && squares.wrist === maxSquare("wrist", "A4");
  if (!normal && !small) fail("unsupported", "No browser replay for these board sizes.");
  const sample = view === "example" ? (small ? await import("./A4Example.json") : await import("./Example.json"))
    : view === "obscured" ? (small ? await import("./A4Obscured.json") : await import("./Obscured.json"))
    : (small ? await import("./A4Straight.json") : await import("./Straight.json"));
  return structuredClone(sample.default) as HomeObservation;
}

export const homeMock: Pick<Api, "visionHome" | "exportHomeBoard"> = {
  visionHome: async (id, view, squares) => {
    checkSimulator(id, squares);
    return replay(view, squares);
  },
  exportHomeBoard: async (id, { board, squares, format, paper }, dest) => {
    checkSimulator(id, squares);
    if (squares[board] > maxSquare(board, paper)) fail("invalidArgument", "Board does not fit paper.");
    if (!dest.toLowerCase().endsWith(`.${format}`)) fail("invalidArgument", "Wrong file extension.");
  },
};
