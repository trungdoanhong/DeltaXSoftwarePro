// What the workspace view draws on top of the robot's reach: the path of the open
// program (its straight moves, read from the text) and the lists of places a tray made.
// It only draws; nothing here moves a robot. OWNER: ui-paths.
import { useDeferredValue, useMemo, useSyncExternalStore } from "react";
import type { VarEntry } from "../../api/types";
import { useT } from "../../i18n";
import { programName } from "../../panels/program/programActions";
import { sessionFor } from "../../panels/program/sessions";
import type { Box } from "../../panels/workspace/geometry";
import { useApp } from "../../store/app";
import { useUi } from "../../store/ui";
import { MAX_MOVES, programPath, projectLists, projectNumbers, workHeight, type ProgramPath, type Xyz } from "./programPath";
import "./paths.css";

/** More places than this are not drawn one by one. */
const MAX_PLACES = 2000;

export interface PathView {
  /** Name of the open program; null when none is open. */
  program: string | null;
  path: ProgramPath;
  /** Lists of places in the project, by name. */
  lists: [string, Xyz[]][];
}

const NO_PATH: ProgramPath = { moves: [], unknown: 0, cut: false };
const noSubscription = () => () => {};
const noSource = () => "";

/** The text of the program open in the Program panel, kept current while it is edited. */
export function useOpenProgramText(on: boolean): { name: string | null; text: string } {
  const id = useUi((s) => s.activeProgram);
  const meta = useApp((s) => (id ? s.programs[id] : undefined));
  const session = on && id && meta ? sessionFor(id) : null;
  const source = useSyncExternalStore(session ? session.subscribe : noSubscription, session ? () => session.getSnapshot().source : noSource);
  // Typing comes first; the drawing follows.
  const text = useDeferredValue(source);
  return { name: meta ? programName(meta) : null, text };
}

/** The path of the program open in the Program panel, kept current while it is edited. */
export function usePathView(on: boolean): PathView {
  const vars = useApp((s) => s.vars) as Record<string, VarEntry>;
  const { name, text } = useOpenProgramText(on);
  const lists = useMemo(() => (on ? projectLists(vars) : new Map<string, Xyz[]>()), [on, vars]);
  const numbers = useMemo(() => (on ? projectNumbers(vars) : new Map<string, number>()), [on, vars]);
  const path = useMemo(() => (on && text ? programPath(text, numbers, lists) : NO_PATH), [on, text, numbers, lists]);
  return { program: name, path, lists: useMemo(() => [...lists.entries()], [lists]) };
}

/** The moves and places of one view: `pick` gives a point's two coordinates in that view. */
export function PathLayer({ box, view, pick }: { box: Box; view: PathView; pick: (p: Xyz) => [number, number] }) {
  const { work, travel } = useMemo(() => {
    const low = workHeight(view.path.moves);
    let work = "";
    let travel = "";
    for (const move of view.path.moves) {
      if (!move.from) continue;
      const [x1, y1] = box.at(...pick(move.from));
      const [x2, y2] = box.at(...pick(move.to));
      const piece = `M${x1.toFixed(1)} ${y1.toFixed(1)}L${x2.toFixed(1)} ${y2.toFixed(1)}`;
      // The lowest moves are the work; everything above them is on the way.
      if (low !== null && move.from.z <= low + 0.5 && move.to.z <= low + 0.5) work += piece;
      else travel += piece;
    }
    return { work, travel };
    // `pick` is a new function on every render of the view; the box says which view it is.
  }, [view.path, box.scale, box.width, box.height]); // eslint-disable-line react-hooks/exhaustive-deps
  let left = MAX_PLACES;
  return (
    <g className="wsv-path" pointerEvents="none">
      <g className="wsv-path-places">
        {view.lists.map(([name, points]) =>
          points.slice(0, Math.max(0, left)).map((p, i) => {
            left--;
            const [cx, cy] = box.at(...pick(p));
            return <circle key={`${name}.${i}`} cx={cx} cy={cy} r={2.2} />;
          }),
        )}
      </g>
      {travel ? <path d={travel} className="wsv-path-travel" /> : null}
      {work ? <path d={work} className="wsv-path-work" /> : null}
    </g>
  );
}

/** One line under the views: what is drawn, and what could not be. */
export function PathNote({ view }: { view: PathView }) {
  const t = useT();
  const parts: string[] = [];
  if (view.program === null) parts.push(t("paths.view.noProgram"));
  else if (view.path.moves.length === 0 && view.path.unknown === 0) parts.push(t("paths.view.none", { name: view.program }));
  else {
    parts.push(t("paths.view.program", { name: view.program, n: view.path.moves.length }));
    if (view.path.unknown > 0) parts.push(t("paths.view.unknown", { n: view.path.unknown }));
    if (view.path.cut) parts.push(t("paths.view.cut", { n: MAX_MOVES }));
  }
  const places = view.lists.reduce((n, [, points]) => n + points.length, 0);
  if (places > 0) parts.push(t("paths.view.lists", { n: places, names: view.lists.map(([name]) => `“${name}”`).join(", ") }));
  return <p className="wsv-path-note">{parts.join(" · ")}</p>;
}
