import type { Api, DeviceId, HomeBoard, HomePaper, HomePrint, HomeSquares } from "../../api";

export interface HomeSettings {
  squares: HomeSquares;
  paper: Record<HomeBoard, HomePaper>;
}

export const defaults: HomeSettings = {
  squares: { base: 60, wrist: 31 },
  paper: { base: "A1", wrist: "A3" },
};

export const minSquare = 20;
export const papers: HomePaper[] = ["A4", "A3", "A2", "A1"];
const width: Record<HomePaper, number> = { A4: 210, A3: 297, A2: 420, A1: 594 };

// Whole millimetres, with at least 10 mm clear on each side of the grid.
export function maxSquare(board: HomeBoard, paper: HomePaper) {
  return Math.min(defaults.squares[board], Math.floor((width[paper] - 20) / 8));
}

export function withPaper(settings: HomeSettings, board: HomeBoard, paper: HomePaper): HomeSettings {
  return {
    paper: { ...settings.paper, [board]: paper },
    squares: { ...settings.squares, [board]: maxSquare(board, paper) },
  };
}

// Pass the exact selection shown when the native Save dialog was opened.
export async function saveBoard(
  api: Pick<Api, "pickSaveFile" | "exportHomeBoard">,
  device: DeviceId,
  request: HomePrint,
  title: string,
) {
  const { board, paper, squares, format } = request;
  const defaultName = `Elbot-${board}-${paper}-${squares[board]}mm.${format}`;
  const dest = await api.pickSaveFile({ title, defaultName, extension: format });
  if (dest) await api.exportHomeBoard(device, request, dest);
  return dest;
}
