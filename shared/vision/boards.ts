import spec from "./charuco.json";

export { spec };
type Board = keyof typeof spec.maxSquare;
type Paper = keyof typeof spec.paper;
export const papers = (Object.keys(spec.paper) as Paper[]).sort((a, b) => spec.paper[a][0] - spec.paper[b][0]);

export function maxSquare(board: Board, paper: Paper) {
  const usable = spec.paper[paper][0] - 2 * spec.margin;
  return Math.min(spec.maxSquare[board], Math.floor(usable / spec.grid));
}

export function smallestPaper(board: Board) {
  const paper = papers.find((p) => maxSquare(board, p) === spec.maxSquare[board]);
  if (!paper) throw new Error("No supported paper fits the default board");
  return paper;
}
