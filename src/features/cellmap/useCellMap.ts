// The cell map of one robot, kept current: the core's layout of the cell (the other robots,
// the cameras, the belts) and the vision jobs are read when the project opens, when the
// Vision panel changes them, when a run starts and when a camera-less belt's list changes;
// the parts come from the variables `detect` writes and ride on with the clock. It only
// reads: no command goes to a device from here. OWNER: ui-cellmap.
import { useEffect, useMemo, useRef, useState } from "react";
import { programsHoldCell } from "../../api/motionReadiness";
import { api } from "../../api";
import type { CellLayout, VarEntry, VisionState, Workspace } from "../../api/types";
import type { Extent } from "../../panels/workspace/geometry";
import { useApp } from "../../store/app";
import { useOpenProgramText } from "../paths/PathLayer";
import { projectLists, projectNumbers } from "../paths/programPath";
import { useCellStore } from "./cellStore";
import {
  extentOf,
  partsOf,
  pickWindows,
  placementsFrom,
  takenBy,
  targetsOf,
  traysOf,
  uncalibrated,
  windowAreas,
  type CellBelt,
  type CellCamera,
  type CellList,
  type CellPart,
  type CellTarget,
  type CellTray,
  type Placement,
  type Clock,
  type Xy,
} from "./model";

/** The drawing goes no further than this many times the reach from the robot. */
const LIMIT = 3;
/** How often riding parts are drawn again, ms. */
const RIDE_MS = 100;
/** How often the age of a still picture is counted again, ms. */
const AGE_MS = 1000;
/** Wait this long after a change before reading the jobs again, ms. */
const SETTLE_MS = 300;

export interface CellView {
  cameras: CellCamera[];
  belts: CellBelt[];
  /** The pick windows of the open program, as areas of the table. */
  windows: Xy[][];
  parts: CellPart[];
  lists: CellList[];
  targets: CellTarget[];
  /** The lists of places (trays, pallets), by name. */
  trays: CellTray[];
  /** Where the other robots stand in this one's coordinates (those calibrated with a camera
   * this one is calibrated with too), by id. */
  placements: Record<string, Placement>;
  /** The colour of each kind of part of each job, by "job:kind" (the part's number). */
  colours: Record<string, string>;
  /** The device that runs or follows each belt job's belt (its encoder or conveyor), by job. */
  conveyors: Record<string, string>;
  /** Jobs whose camera has no calibration yet, by name. */
  uncalibrated: string[];
  /** What the top view must show to hold all of it. */
  extent: Extent;
  /** Part of the cell lies further away than the drawing goes. */
  cut: boolean;
  /** Now, on the core's clock, ms. */
  now: number;
}

const NO_VARS: Record<string, VarEntry> = {};
const isVision = (name: string) => name.startsWith("VisionLists.") || name.startsWith("VisionItems.");

/** The vision jobs and calibrations of the open project. */
function useVisionState(on: boolean): VisionState | null {
  const project = useApp((s) => s.project?.path ?? null);
  const changes = useCellStore((s) => s.changes);
  const running = useApp((s) => programsHoldCell(s.cell));
  const [loaded, setLoaded] = useState<{ project: string | null; state: VisionState } | null>(null);
  useEffect(() => {
    if (!on) return;
    let alive = true;
    const timer = setTimeout(() => {
      api.visionState().then(
        (state) => alive && setLoaded({ project, state }),
        () => {
          // Without the jobs the drawing shows the robot only, as before.
        },
      );
    }, SETTLE_MS);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [on, project, changes, running]);
  return loaded && loaded.project === project ? loaded.state : null;
}

/**
 * The core's layout of the cell in `robot`'s coordinates, read again with the vision state
 * and whenever the list of a belt without a camera changes (its places say where it runs).
 */
function useLayout(on: boolean, robot: string, jobs: VisionState["jobs"] | undefined, vars: Record<string, VarEntry>): CellLayout | null {
  const project = useApp((s) => s.project?.path ?? null);
  const robots = useApp((s) => s.deviceOrder.filter((d) => s.devices[d]?.config.kind === "robot").join("\n"));
  const lists = new Set((jobs ?? []).filter((j) => !j.camera && j.belt).map((j) => j.output.list.toLowerCase()));
  // Only whether a place is on a list and where across the belt it lies moves the strip:
  // read again when a list gets or loses places, not at each place the belt carries on.
  const placesKey = Object.values(vars)
    .filter((v) => lists.has(v.name.toLowerCase()) && v.value.type === "map")
    .map((v) => `${v.name}:${v.value.type === "map" ? Object.keys(v.value.value).filter((k) => /^\d+$/.test(k)).length : 0}`)
    .join("|");
  const [loaded, setLoaded] = useState<{ key: string; layout: CellLayout } | null>(null);
  const key = `${project}\n${robot}`;
  useEffect(() => {
    if (!on || jobs === undefined) return;
    let alive = true;
    const timer = setTimeout(() => {
      api.cellLayout(robot).then(
        (layout) => alive && setLoaded({ key, layout }),
        () => {
          // Without the layout the drawing shows the robot and the trays only.
        },
      );
    }, SETTLE_MS);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [on, key, robot, jobs, robots, placesKey]);
  return loaded && loaded.key === key ? loaded.layout : null;
}

/**
 * How far this computer's clock is ahead of the core's (a browser at the remote door has
 * its own clock), measured whenever a vision variable arrives: ms.
 */
function useClockLead(vars: Record<string, VarEntry>): number {
  const seen = useRef<Map<string, number> | null>(null);
  const lead = useRef(0);
  const before = seen.current;
  const next = new Map<string, number>();
  let fresh: number | null = null;
  for (const entry of Object.values(vars)) {
    if (!isVision(entry.name)) continue;
    next.set(entry.name, entry.updatedAt);
    // Only what arrives while we watch says anything about the clocks.
    if (before && before.get(entry.name) !== entry.updatedAt) fresh = Math.max(fresh ?? -Infinity, entry.updatedAt);
  }
  if (fresh !== null) lead.current = Date.now() - fresh;
  seen.current = next;
  return lead.current;
}

/**
 * The rows of belt lists the robot has gone for, remembered until the list holds another
 * picture: the item that said so is soon read again for the next part.
 */
function useTaken(vars: Record<string, VarEntry>): ReadonlySet<string> {
  const kept = useRef<{ pictures: Map<string, number | null>; rows: Set<string> }>({ pictures: new Map(), rows: new Set() });
  const { pictures, rows } = kept.current;
  for (const entry of Object.values(vars)) {
    if (!entry.name.startsWith("VisionLists.") || entry.value.type !== "map") continue;
    const list = entry.name.slice("VisionLists.".length);
    const capture = entry.value.value.CaptureNs;
    const picture = capture?.type === "number" ? capture.value : null;
    if (pictures.get(list) === picture) continue;
    pictures.set(list, picture);
    for (const key of [...rows]) if (key.startsWith(`${list}.`)) rows.delete(key);
  }
  for (const key of takenBy(vars)) rows.add(key);
  return rows;
}

export function useCellMap(robot: string, ws: Workspace | null, on: boolean): CellView | null {
  const active = on && ws != null;
  const vision = useVisionState(active);
  const vars = useApp((s) => (active ? s.vars : NO_VARS)) as Record<string, VarEntry>;
  const devices = useApp((s) => s.devices);
  const running = useApp((s) => programsHoldCell(s.cell));
  const { text } = useOpenProgramText(active);
  const lead = useClockLead(vars);
  const [, setTick] = useState(0);

  const reach = ws?.radius ?? 0;
  const limit = reach * LIMIT;
  const jobs = vision?.jobs;
  const setups = vision?.setups;
  const trays = useMemo(() => (active ? traysOf([...projectLists(vars).entries()], limit) : []), [active, vars, limit]);
  const layout = useLayout(active, robot, jobs, vars);
  const placements = useMemo(() => placementsFrom(layout?.robots ?? []), [layout]);
  const fixed = useMemo(() => {
    if (reach <= 0) return null;
    // Until the layout is read (or when it cannot be), the trays alone are drawn.
    const cameras = layout?.cameras ?? [];
    const belts = layout?.belts ?? [];
    const shapes = [...cameras.map((c) => c.outline), ...belts.map((b) => b.band), ...trays.map((tray) => tray.outline)];
    const { extent, cut } = extentOf(reach, shapes, limit);
    const colours: Record<string, string> = {};
    for (const job of jobs ?? []) for (const part of job.parts) if (part.color) colours[`${job.name}:${part.id}`] = part.color;
    const conveyors: Record<string, string> = {};
    for (const job of jobs ?? []) {
      const device = job.belt?.encoder ?? job.belt?.conveyor ?? null;
      if (device) conveyors[job.name] = device;
    }
    return { cameras, belts, trays, extent, cut, placements, colours, conveyors, uncalibrated: jobs && setups ? uncalibrated(jobs, setups) : [] };
  }, [layout, jobs, setups, trays, reach, limit, placements]);
  const windows = useMemo(
    () => (fixed && text ? pickWindows(text, projectNumbers(vars)).flatMap((w) => windowAreas(w, fixed.belts, reach)) : []),
    [fixed, text, vars, reach],
  );

  const encoders: Clock["encoders"] = {};
  for (const job of jobs ?? []) {
    const id = job.belt?.encoder;
    if (id) encoders[id] = devices[id]?.connection === "connected" ? devices[id]?.state.encoder?.position : null;
  }
  const clock: Clock = { now: Date.now() - lead, encoders };
  const taken = useTaken(vars);
  const found = fixed ? partsOf(vars, jobs ?? [], clock, limit, taken) : null;
  // A part a program is going for is only worth a mark while a program runs, and only if it
  // was read in this run (when the view saw the run start; else every part read counts).
  const run = useRef({ running, startedAt: 0 });
  if (running !== run.current.running) run.current = { running, startedAt: running ? Date.now() : 0 };
  const targets = fixed && running ? targetsOf(vars, clock, limit, run.current.startedAt === 0 ? 0 : run.current.startedAt - lead - 500, robot) : [];

  // Riding parts are drawn again ten times a second; the age of a still picture each second.
  const riding = (found?.lists.some((l) => l.moving && l.shown > 0) ?? false) || (targets.length > 0 && (found?.lists.some((l) => l.moving) ?? false));
  const counting = (found?.lists.length ?? 0) > 0;
  useEffect(() => {
    if (!riding && !counting) return;
    const timer = setInterval(() => setTick((n) => n + 1), riding ? RIDE_MS : AGE_MS);
    return () => clearInterval(timer);
  }, [riding, counting]);

  if (!fixed || !found) return null;
  return { ...fixed, windows, parts: found.parts, lists: found.lists, targets, now: clock.now };
}
