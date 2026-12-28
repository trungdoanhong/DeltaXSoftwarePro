// Workspace view: where the robot's tool is, seen from above and from the side, inside the
// reach the app checks moves against, with the taught points. Follows the device selected in
// the control panel.
//
// With "Use the mouse" on, a click places a target (snapped to taught points, the centre or
// the jog step); the robot moves only when the operator confirms it (Go, Enter or a double
// click). The wheel changes the target's Z, never the robot's. In Follow mode the robot
// goes after the pointer while the left button is held (the core plans a smooth path) and
// slows to a stop on release. Esc stays STOP. With 3D on, the robot model is drawn instead of
// the two views (display only, loaded on demand).
// OWNER: ui-core.
import {
  IconArrowRight,
  IconBox,
  IconCopy,
  IconHandMove,
  IconLayoutGrid,
  IconMapPinPlus,
  IconPointer,
  IconRadar2,
  IconRoute,
  IconSquarePlus,
  IconTextPlus,
  IconEraser,
  IconScribble,
  IconX,
} from "@tabler/icons-react";
import { robotInUse } from "../../store/inUse";
import {
  lazy,
  Suspense,
  useEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent as ReactMouseEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import { api } from "../../api";
import type { BeltDrawing, DeviceInfo, KeepOut } from "../../api/types";
import { Segmented } from "../../components/Segmented";
import { formatCoord, formatPlain } from "../../components/format";
import { CellNote } from "../../features/cellmap/CellLayer";
import { cellUi, useCellStore } from "../../features/cellmap/cellStore";
import { useCellMap } from "../../features/cellmap/useCellMap";
import { feederProject, feederRobot, readFeederTray } from "../../features/templates/feeder";
import { useTask } from "../../workspace/tasks";
import { useTracked } from "../../features/cellmap/useTracked";
import { useWorkspaceReplay } from "../../features/dryview/useWorkspaceReplay";
import { DryRunTimeline } from "../../features/dryview/Timeline";
import type { Cell3D, OtherRobot } from "../../features/robot3d/Robot3DView";
import { PathNote, usePathView } from "../../features/paths/PathLayer";
import { modelUrl } from "../../features/robot3d/models";
import { robot3dUi, useRobot3dStore } from "../../features/robot3d/robot3dStore";
import { toolTipOf } from "../../api/armPose";
import { trailUi, useTcpTrail } from "../../features/robot3d/trailStore";
import { pathsUi, usePathsUi } from "../../features/paths/pathsUi";
import { Menu, type MenuEntry } from "../../components/Menu";
import { useT } from "../../i18n";
import { useApp, useDevices, useProfile } from "../../store/app";
import { patchVision, refreshVision, withJob } from "../../store/vision";
import { programInsert } from "../../store/programInsert";
import { ui, useUi } from "../../store/ui";
import type { PanelProps } from "../../workspace/panels";
import { fittedAxes } from "../control/axes";
import { controlBlock, deviceBlock, motionBlock } from "../control/guard";
import { moveLine, nextPointName, pointFor, taughtPoints } from "../control/points";
import { useDeviceActions } from "../control/useDeviceActions";
import { effectiveWorkspace, type Box } from "../../api/geometry";
import {
  nudgeZ,
  reachable,
  snapPointer,
  targetFrom,
  targetLine,
  travel,
  type Target,
  type View,
  type Xyz,
} from "./pointer";
import { useFollow } from "./useFollow";
import { drawnWith } from "../../features/cellmap/beltDrawing";
import { addedBox, boxesSave, MAX_BOXES, movedBoxes, pointAllowed, pointWrite } from "./cellEdits";
import { SideView, TopView, type Hover, type Pointer } from "./WorkspaceViews";
import "./WorkspacePanel.css";

const Robot3DView = lazy(() => import("../../features/robot3d/Robot3DView"));

export function WorkspacePanel(_props: PanelProps) {
  const t = useT();
  const activeId = useUi((s) => s.activeDevice);
  const devices = useDevices();
  const robots = devices.filter((d) => d.config.kind === "robot");
  const device = robotInUse(robots, activeId);

  if (!device) {
    return (
      <div className="wsv wsv-empty">
        <IconRadar2 size={28} stroke={1.4} aria-hidden />
        <p>{t("workspace.noRobot")}</p>
      </div>
    );
  }
  return <RobotView key={device.config.id} device={device} robots={robots} />;
}

/** Wheel travel (pixels) that counts as one notch. */
const WHEEL_NOTCH = 100;

type Mode = "place" | "follow";

function RobotView({ device, robots }: { device: DeviceInfo; robots: DeviceInfo[] }) {
  const t = useT();
  const id = device.config.id;
  const profile = useProfile(device.config.profile);
  const vars = useApp((s) => s.vars);
  const tray = useMemo(() => readFeederTray(vars.Tray?.value), [vars.Tray]);
  const cell = useApp((s) => s.cell);
  const settings = useApp((s) => s.settings);
  const devices = useDevices();
  // Another robot's points are places in its own coordinates: not in this picture.
  const points = useMemo(() => {
    const robots = devices.filter((d) => d.config.kind === "robot").map((d) => d.config.id);
    return taughtPoints(vars).filter((p) => pointFor(p.taughtBy, id, robots) !== "other");
  }, [vars, devices, id]);
  // A point taught on an arm moves with its tool turn.
  const pointLine = (name: string) => moveLine(name, points.find((p) => p.name === name)?.point);
  const ws = effectiveWorkspace(profile?.workspace ?? null, device.config.options.workspace);
  const robot = device.state.robot;
  const connected = device.connection === "connected";
  const pos = connected ? (robot?.position ?? null) : null;
  const actions = useDeviceActions(id);
  const toolFrameJog = useUi((s) => s.toolFrameJog[id] === true);
  const showPath = usePathsUi((s) => s.show);
  const pathView = usePathView(showPath && ws != null);
  const has3d = modelUrl(device.config.profile) != null;
  const show3d = useRobot3dStore((s) => s.show) && has3d;
  // The trail of the tool's tip, from where the robot reports it. On an arm with a tool the
  // position is the tip's and the arm turns about it: the trail fills in how the tip swings.
  const options = device.config.options;
  const armTip = (profile?.joints?.length ?? 0) === 6 ? toolTipOf(options.toolLength, options.toolOffset) : null;
  const trail = useTcpTrail(id, robot?.positionTrusted ? pos : null, armTip);
  const showCell = useCellStore((s) => s.show);
  const cellView = useCellMap(id, ws, showCell);

  const { dryAt, playback, sample, played, load } = useWorkspaceReplay(id, show3d);

  // ── the cell in 3D, and moving points and boxes there ──
  const [editing, setEditing] = useState(false);
  const [revision, setRevision] = useState(0);
  const tableZ = device.config.options.tableZ ?? null;
  const boxes = device.config.options.keepOut;
  // The machines of the cell: what rides the belts, the conveyors' names, a cabinet for every
  // PLC or I/O module of the project.
  const tracked = useTracked(id, show3d && showCell);
  const allDevices = useApp((s) => s.devices);
  const guidedView = useTask(s => s.observer?.scene);
  const feeder = showCell && connected && !playback && feederProject(vars) && feederRobot(Object.values(allDevices)) ? tray : null;
  const conveyorNames = useMemo(() => {
    const names: Record<string, string> = {};
    for (const [job, device] of Object.entries(cellView?.conveyors ?? {})) names[job] = allDevices[device]?.config.name ?? device;
    return names;
  }, [cellView?.conveyors, allDevices]);
  const cabinetNames = Object.values(allDevices)
    .filter((d) => d.config.kind === "io")
    .map((d) => d.config.name)
    .join("\n");
  const cell3d = useMemo<Cell3D | null>(
    () =>
      show3d && (showCell || editing || playback)
        ? {
            tableZ,
            boxes: boxes ?? [],
            belts: showCell ? (cellView?.belts ?? []) : [],
            cameras: showCell ? (cellView?.cameras ?? []) : [],
            pictures: cellView?.pictures,
            colours: cellView?.colours,
            conveyors: conveyorNames,
            cabinets: showCell && cabinetNames ? cabinetNames.split("\n") : [],
          }
        : null,
    [show3d, showCell, editing, playback, tableZ, boxes, cellView?.belts, cellView?.cameras, cellView?.pictures, cellView?.colours, conveyorNames, cabinetNames],
  );
  // The other robots of the cell, where a camera both are calibrated with says they stand. The
  // tables' heights, when both are set, say how much higher one stands than the other.
  const profiles = useApp((s) => s.profiles);
  const placements = showCell ? cellView?.placements : undefined;
  const others = useMemo<OtherRobot[]>(() => {
    if (!show3d || !placements) return [];
    return robots.flatMap((other) => {
      const place = placements[other.config.id];
      if (!place || other.config.id === id) return [];
      const otherProfile = profiles.find((p) => p.id === other.config.profile);
      const otherTable = other.config.options.tableZ;
      const z = tableZ != null && otherTable != null ? tableZ - otherTable : 0;
      return [
        {
          id: other.config.id,
          name: other.config.name,
          profile: other.config.profile,
          geometry: otherProfile?.geometry ?? null,
          axes: otherProfile ? fittedAxes(otherProfile, other.config.options) : [],
          pos: other.connection === "connected" ? (other.state.robot?.position ?? null) : null,
          toolOn: other.state.robot?.endEffector?.on === true,
          effector: other.config.options.endEffector ?? null,
          toolLength: other.config.options.toolLength ?? null,
          place: { ...place, z },
        },
      ];
    });
  }, [show3d, placements, robots, id, profiles, tableZ]);
  const fromTo = (x: number, y: number, was: [number, number]) => ({
    x: formatPlain(x, 1),
    y: formatPlain(y, 1),
    fromX: formatPlain(was[0], 1),
    fromY: formatPlain(was[1], 1),
  });
  const movePoint = (name: string, xy: [number, number]) => {
    const write = pointWrite(vars, name, xy);
    const was = points.find((p) => p.name.toLowerCase() === name.toLowerCase());
    if (!write || !was) return;
    api
      .setVar(write.name, write.value, write.persistent, was.taughtBy)
      .then(() => ui.toast("success", t("workspace.edit.pointMoved", { name: write.name, ...fromTo(xy[0], xy[1], [was.point.x, was.point.y]) })))
      .catch((e: unknown) => {
        ui.toastError(e);
        setRevision((n) => n + 1);
      });
  };
  const saveBoxes = (next: KeepOut[], done: () => void) => {
    api
      .updateDevice(boxesSave(device, next))
      .then(done)
      .catch((e: unknown) => {
        ui.toastError(e);
        setRevision((n) => n + 1);
      });
  };
  const moveBox = (index: number, xy: [number, number], start: [number, number]) => {
    const list = boxes ?? [];
    const box = list[index];
    if (!box) return;
    saveBoxes(movedBoxes(list, index, xy, start), () =>
      ui.toast("success", t("workspace.edit.boxMoved", { name: box.name, ...fromTo(xy[0], xy[1], start) })),
    );
  };
  // A belt's place is only drawn: the numbers are saved in its vision job, the rest of which stays.
  const moveBelt = async (name: string, change: Partial<BeltDrawing>) => {
    try {
      const job = useApp.getState().vision?.jobs.find((j) => j.name === name);
      if (!job?.belt) return setRevision((n) => n + 1);
      const saved = await api.visionSaveJob({ ...job, belt: { ...job.belt, drawn: drawnWith(job.belt.drawn, change) } });
      patchVision((v) => ({ ...v, jobs: withJob(v.jobs, saved) }));
      ui.toast("success", t("workspace.edit.beltMoved", { name }));
    } catch (e) {
      await refreshVision();
      ui.toastError(e);
      setRevision((n) => n + 1);
    }
  };
  const addBox = () => {
    const list = boxes ?? [];
    const next = addedBox(list, t("control.cell.boxN", { n: list.length + 1 }), [0, 0], tableZ, ws?.zMin ?? 0);
    if (next.length > list.length) saveBoxes(next, () => undefined);
  };

  // Draw as wide as the panel, within reason.
  const root = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(260);
  useEffect(() => {
    const el = root.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => {
      setWidth(Math.max(160, Math.min(420, Math.floor(entry.contentRect.width) - 24)));
    });
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  // ── mouse control ──
  const [mouse, setMouse] = useState(false);
  const [target, setTarget] = useState<Target | null>(null);
  const [hover, setHover] = useState<Hover | null>(null);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);
  const [mode, setMode] = useState<Mode>("place");

  const step = settings?.jog.step ?? 1;
  const feed = settings?.jog.feed ?? 50;
  const limit = settings?.safety.limitSpeed ? settings.safety.speedLimit : null;
  const block = motionBlock(
    controlBlock(deviceBlock(device, cell), robot?.stopped ?? false),
    robot?.homed ?? "unknown",
    settings?.safety.requireHome ?? true,
  );
  const out = target != null && ws != null && !reachable(ws, target);
  const goReason = block
    ? t(`control.block.${block}`)
    : !pos
      ? t("control.positionUnknown")
      : out
        ? t("workspace.target.out")
        : null;
  const going = actions.isPending("mouseGo");

  // ── follow ──
  const follow = useFollow(id, feed);
  const followReason = block ? t(`control.block.${block}`) : !pos ? t("control.positionUnknown") : null;
  /** The view being dragged and where the robot was when the button went down. */
  const drag = useRef<{ view: View; base: Xyz } | null>(null);
  const followTo = useRef<Target | null>(null);
  const aim = (to: Target) => {
    followTo.current = to;
    setTarget(to);
    follow.move({ x: to.x, y: to.y, z: to.z });
  };
  const release = () => {
    if (!drag.current) return;
    drag.current = null;
    followTo.current = null;
    follow.stop();
    setTarget(null);
  };
  const following = drag.current != null && follow.state !== "idle";

  const go = (to: Target | null = target) => {
    if (!to || goReason || going) return;
    void actions
      .run("mouseGo", { type: "moveTo", target: { x: to.x, y: to.y, z: to.z }, relative: false, motion: { feed } })
      .then((ok) => {
        // Arrived: the ghost is done, unless another target was placed meanwhile.
        if (ok) setTarget((now) => (now === to ? null : now));
      });
  };

  const teach = async (to: Target) => {
    const name = nextPointName(vars);
    const value = { type: "point3" as const, value: { x: to.x, y: to.y, z: to.z } };
    try {
      await api.setVar(name, value, true, id);
      ui.toast("success", t("workspace.taught", { name }));
      setTarget({ ...to, point: name });
    } catch (e) {
      ui.toastError(e);
    }
  };

  const insert = async (to: Target) => {
    const line = to.point ? pointLine(to.point) : targetLine(to);
    if (programInsert.insertLine(line)) {
      ui.toast("success", t("workspace.inserted"), line);
      return;
    }
    try {
      await navigator.clipboard.writeText(line);
      ui.toast("info", t("control.points.copied"), line);
    } catch {
      ui.toast("warning", t("control.points.noProgram"), line);
    }
  };

  const copy = async (to: Target) => {
    const text = `X${formatPlain(to.x)} Y${formatPlain(to.y)} Z${formatPlain(to.z)}`;
    try {
      await navigator.clipboard.writeText(text);
      ui.toast("success", t("workspace.copied", { text }));
    } catch (e) {
      ui.toastError(e);
    }
  };

  // The wheel needs a listener that may cancel scrolling (React's is passive).
  // A notch of a mouse wheel is one step; a trackpad's many small deltas add up to one.
  const wheel = useRef<(e: WheelEvent) => void>(() => {});
  const wheelSum = useRef(0);
  wheel.current = (e: WheelEvent) => {
    const dragging = drag.current;
    if (mode === "follow" && dragging && followTo.current && e.deltaY !== 0) {
      // Dragging over the top view: the wheel moves the robot's Z along.
      e.preventDefault();
      if (dragging.view !== "top") return;
      const delta = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY;
      if (Math.sign(delta) !== Math.sign(wheelSum.current)) wheelSum.current = 0;
      wheelSum.current += delta;
      const notches = Math.trunc(wheelSum.current / WHEEL_NOTCH);
      if (notches === 0) return;
      wheelSum.current -= notches * WHEEL_NOTCH;
      let next = followTo.current;
      for (let i = 0; i < Math.abs(notches); i++) next = nudgeZ(next, -notches, step);
      dragging.base = { ...dragging.base, z: next.z };
      aim(next);
      return;
    }
    if (mode !== "place" || !mouse || !target || e.deltaY === 0) return;
    e.preventDefault();
    const delta = e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY;
    // Turning the other way starts afresh.
    if (Math.sign(delta) !== Math.sign(wheelSum.current)) wheelSum.current = 0;
    wheelSum.current += delta;
    const notches = Math.trunc(wheelSum.current / WHEEL_NOTCH);
    if (notches === 0) return;
    wheelSum.current -= notches * WHEEL_NOTCH;
    setTarget((now) => {
      let next = now;
      for (let i = 0; next && i < Math.abs(notches); i++) next = nudgeZ(next, -notches, step);
      return next;
    });
  };
  // One stable ref per view, so the listener is added once per drawing.
  const wheelRefs = useMemo(() => {
    const listener = (e: WheelEvent) => wheel.current(e);
    const make = () => {
      let el: SVGSVGElement | null = null;
      return (next: SVGSVGElement | null) => {
        if (next === el) return;
        el?.removeEventListener("wheel", listener);
        next?.addEventListener("wheel", listener, { passive: false });
        el = next;
      };
    };
    return { top: make(), side: make() };
  }, []);

  const pointerAt = (view: View, box: Box, e: ReactMouseEvent<SVGSVGElement>): Hover => {
    const r = e.currentTarget.getBoundingClientRect();
    const dragging = drag.current;
    const snapped = snapPointer(e.clientX - r.left, e.clientY - r.top, {
      view,
      box,
      points,
      // Following: a 0.1 mm grid, so the robot moves as finely as the pointer.
      step: mode === "follow" ? 0.1 : step,
      lockAxis: e.shiftKey,
      free: e.altKey,
      from: dragging?.base ?? pos ?? target,
    });
    return { view, ...snapped };
  };
  /** Where a follow goes for a pointer over `view`: the view's two axes, the third as at the press. */
  const followAt = (h: Hover, base: Xyz): Target => {
    const taught = h.point ? points.find((p) => p.name === h.point) : undefined;
    // Dragged onto a taught point: its view coordinates, the third axis stays.
    const next = targetFrom(h.view, h.h, h.v, base, h.point);
    return taught ? { ...next, point: taught.name } : next;
  };
  const place = (h: Hover): Target => {
    const base: Xyz = target ?? pos ?? { x: 0, y: 0, z: ws?.zMax ?? 0 };
    const next = targetFrom(h.view, h.h, h.v, base, h.point);
    // A snapped point brings its third coordinate too.
    const taught = h.point ? points.find((p) => p.name === h.point) : undefined;
    const placed = taught ? { ...taught.point, point: taught.name } : next;
    setTarget(placed);
    return placed;
  };

  const followBind = (view: View, box: Box) => ({
    ref: wheelRefs[view],
    tabIndex: 0,
    className: `wsv-live wsv-follow${following ? " is-following" : ""}`,
    "aria-disabled": followReason != null,
    onPointerDown: (e: ReactPointerEvent<SVGSVGElement>) => {
      if (e.button !== 0) return;
      e.preventDefault();
      e.currentTarget.focus();
      if (followReason || !pos) {
        ui.toast("warning", followReason ?? t("control.positionUnknown"));
        return;
      }
      e.currentTarget.setPointerCapture(e.pointerId);
      const base: Xyz = { x: pos.x, y: pos.y, z: pos.z };
      drag.current = { view, base };
      wheelSum.current = 0;
      const to = followAt(pointerAt(view, box, e), base);
      followTo.current = to;
      setTarget(to);
      follow.start({ x: to.x, y: to.y, z: to.z });
    },
    onPointerMove: (e: ReactPointerEvent<SVGSVGElement>) => {
      const h = pointerAt(view, box, e);
      setHover(h);
      const dragging = drag.current;
      if (dragging && dragging.view === view) aim(followAt(h, dragging.base));
    },
    onPointerUp: release,
    onPointerCancel: release,
    onLostPointerCapture: release,
    onMouseLeave: () => setHover(null),
    onContextMenu: (e: ReactMouseEvent<SVGSVGElement>) => e.preventDefault(),
  });

  const pointer: Pointer = {
    on: mouse,
    following,
    target: mouse ? target : null,
    hover: mouse ? hover : null,
    out,
    bind: (view, box) =>
      mouse && mode === "follow"
        ? followBind(view, box)
        : mouse
          ? {
            ref: wheelRefs[view],
            tabIndex: 0,
            className: "wsv-live",
            onMouseMove: (e) => setHover(pointerAt(view, box, e)),
            onMouseLeave: () => setHover(null),
            onClick: (e) => place(pointerAt(view, box, e)),
            onDoubleClick: (e) => go(place(pointerAt(view, box, e))),
            onContextMenu: (e) => {
              e.preventDefault();
              place(pointerAt(view, box, e));
              setMenu({ x: e.clientX, y: e.clientY });
            },
            onKeyDown: (e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                go();
              } else if ((e.key === "Delete" || e.key === "Backspace") && target) {
                e.preventDefault();
                setTarget(null);
              }
            },
          }
          : { ref: wheelRefs[view] },
  };

  const trip = target ? travel(pos, target, feed, limit) : null;
  const menuItems: MenuEntry[] = target
    ? [
        {
          id: "go",
          label: t("workspace.menu.go"),
          icon: <IconArrowRight size={15} />,
          hint: "↵",
          disabled: goReason != null || going,
          title: goReason ?? undefined,
          onSelect: () => go(),
        },
        {
          id: "teach",
          label: target.point ? t("workspace.menu.isPoint", { name: target.point }) : t("workspace.menu.teach", { name: nextPointName(vars) }),
          icon: <IconMapPinPlus size={15} />,
          disabled: target.point != null,
          onSelect: () => void teach(target),
        },
        {
          id: "insert",
          label: t("workspace.menu.insert"),
          icon: <IconTextPlus size={15} />,
          title: target.point ? pointLine(target.point) : targetLine(target),
          onSelect: () => void insert(target),
        },
        { id: "copy", label: t("workspace.menu.copy"), icon: <IconCopy size={15} />, onSelect: () => void copy(target) },
        "separator",
        { id: "clear", label: t("workspace.menu.clear"), icon: <IconX size={15} />, hint: "Del", onSelect: () => setTarget(null) },
      ]
    : [];

  return (
    <div className="wsv" ref={root}>
      <header className="wsv-head">
        {robots.length > 1 ? (
          <select
            className="select"
            aria-label={t("control.device")}
            value={device.config.id}
            onChange={(e) => ui.setActiveDevice(e.target.value)}
          >
            {robots.map((d) => (
              <option key={d.config.id} value={d.config.id}>
                {d.config.name}
              </option>
            ))}
          </select>
        ) : (
          <span className="wsv-name">{device.config.name}</span>
        )}
        <span className="wsv-pos selectable">
          {pos ? `X${formatCoord(pos.x)} Y${formatCoord(pos.y)} Z${formatCoord(pos.z)}` : t("control.positionUnknown")}
        </span>
        {has3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${show3d ? " is-on" : ""}`}
            aria-pressed={show3d}
            title={t("robot3d.toggle.hint")}
            onClick={() => {
              release();
              setMouse(false);
              setTarget(null);
              setHover(null);
              robot3dUi.setShow(!show3d);
            }}
          >
            <IconBox size={15} aria-hidden />
            {t("robot3d.toggle")}
          </button>
        ) : null}
        {show3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${trail ? " is-on" : ""}`}
            aria-pressed={trail != null}
            title={t("workspace.trail.hint")}
            onClick={() => trailUi.setOn(trail == null)}
          >
            <IconScribble size={15} aria-hidden />
            {t("workspace.trail")}
          </button>
        ) : null}
        {show3d && trail ? (
          <button
            type="button"
            className="btn ghost icon sm"
            title={t("workspace.trail.clear")}
            aria-label={t("workspace.trail.clear")}
            disabled={trail.points.length < 2}
            onClick={() => trailUi.clear(id)}
          >
            <IconEraser size={15} aria-hidden />
          </button>
        ) : null}
        {ws && !show3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${showPath ? " is-on" : ""}`}
            aria-pressed={showPath}
            title={t("paths.view.toggle.hint")}
            onClick={() => pathsUi.setShow(!showPath)}
          >
            <IconRoute size={15} aria-hidden />
            {t("paths.view.toggle")}
          </button>
        ) : null}
        {ws ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${showCell ? " is-on" : ""}`}
            aria-pressed={showCell}
            title={t("cellmap.toggle.hint")}
            onClick={() => cellUi.setShow(!showCell)}
          >
            <IconLayoutGrid size={15} aria-hidden />
            {t("cellmap.toggle")}
          </button>
        ) : null}
        {show3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${editing ? " is-on" : ""}`}
            aria-pressed={editing}
            title={t("workspace.edit.hint")}
            onClick={() => setEditing((on) => !on)}
          >
            <IconHandMove size={15} aria-hidden />
            {t("workspace.edit")}
          </button>
        ) : null}
        {show3d && editing ? (
          <button
            type="button"
            className="btn sm wsv-mouse"
            disabled={(boxes?.length ?? 0) >= MAX_BOXES}
            title={t("workspace.edit.addBox.hint")}
            onClick={addBox}
          >
            <IconSquarePlus size={15} aria-hidden />
            {t("workspace.edit.addBox")}
          </button>
        ) : null}
        {ws && !show3d ? (
          <button
            type="button"
            className={`btn sm wsv-mouse${mouse ? " is-on" : ""}`}
            aria-pressed={mouse}
            title={t("workspace.mouse.hint")}
            onClick={() => {
              release();
              setMouse((on) => !on);
              setTarget(null);
              setHover(null);
            }}
          >
            <IconPointer size={15} aria-hidden />
            {t("workspace.mouse")}
          </button>
        ) : null}
      </header>

      {mouse && ws && !show3d ? (
        <Segmented
          label={t("workspace.mode.label")}
          value={mode}
          onChange={(next) => {
            release();
            setTarget(null);
            setMode(next);
          }}
          options={[
            { value: "place", label: t("workspace.mode.place"), title: t("workspace.mode.place.hint") },
            { value: "follow", label: t("workspace.mode.follow"), title: t("workspace.mode.follow.hint") },
          ]}
        />
      ) : null}

      {mouse && ws && !show3d && mode === "follow" ? (
        <div className="wsv-target" data-mode="follow" data-on={following} data-empty={!following} role="status">
          {following && target ? (
            <span className="wsv-target-text selectable">
              <strong>
                {t("workspace.follow.on")} X{formatPlain(target.x, 1)} Y{formatPlain(target.y, 1)} Z{formatPlain(target.z, 1)}
              </strong>
              <span>{t("workspace.follow.speed", { feed: formatPlain(limit != null ? Math.min(feed, limit) : feed) })}</span>
            </span>
          ) : (
            <span className="wsv-target-text">
              {followReason ?? t("workspace.follow.help", { feed: formatPlain(limit != null ? Math.min(feed, limit) : feed) })}
            </span>
          )}
        </div>
      ) : null}

      {mouse && ws && !show3d && mode === "place" ? (
        <div className="wsv-target" data-out={out} data-empty={target == null} role="status">
          {target ? (
            <>
              <span className="wsv-target-text selectable">
                <strong>
                  {t("workspace.target")} X{formatPlain(target.x)} Y{formatPlain(target.y)} Z{formatPlain(target.z)}
                </strong>
                <span>
                  {[
                    target.point ? t("workspace.target.at", { name: target.point }) : null,
                    trip ? t("workspace.target.travel", { mm: formatPlain(trip.mm, 1), s: formatPlain(trip.s, 1) }) : null,
                    goReason,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
              <button
                type="button"
                className="btn primary sm"
                disabled={goReason != null || going}
                title={goReason ?? t("workspace.go.hint")}
                onClick={() => go()}
              >
                <IconArrowRight size={15} aria-hidden />
                {t("workspace.go")}
              </button>
              <button type="button" className="btn sm" onClick={() => setTarget(null)} title={t("workspace.clear.hint")}>
                {t("workspace.clear")}
              </button>
            </>
          ) : (
            <span className="wsv-target-text">{t("workspace.help")}</span>
          )}
        </div>
      ) : null}

      {show3d ? (
        <Suspense fallback={<p className="wsv-note">{t("robot3d.loading")}</p>}>
          <Robot3DView
            feeder={feeder}
            guidedView={feeder ? guidedView : undefined}
            profile={device.config.profile}
            profileName={profile?.name ?? device.config.profile}
            geometry={profile?.geometry ?? null}
            pos={sample ? { x: sample.x, y: sample.y, z: sample.z, w: sample.w } : pos}
            joints={sample ? sample.joints : connected ? (robot?.joints ?? null) : null}
            moving={sample || !connected ? undefined : robot?.moving}
            ws={ws}
            points={points}
            axes={profile ? fittedAxes(profile, device.config.options) : []}
            cell={cell3d}
            playback={played}
            load={load}
            loadAt={dryAt}
            editing={editing}
            onMovePoint={movePoint}
            onMoveBox={moveBox}
            onMoveBelt={(job, change) => void moveBelt(job, change)}
            allowPoint={(p) => pointAllowed(ws, p)}
            revision={revision}
            below={<DryRunTimeline device={id} />}
            others={others}
            tracked={tracked}
            toolOn={robot?.endEffector?.on === true}
            effector={device.config.options.endEffector ?? null}
            toolLength={device.config.options.toolLength ?? null}
            toolOffset={device.config.options.toolOffset ?? null}
            tcpAxes={toolFrameJog ? "tool" : "robot"}
            trail={trail}
            names={[device.config.id, device.config.name]}
          />
        </Suspense>
      ) : null}
      {ws && !show3d ? (
        <>
          <TopView ws={ws} size={width} pos={pos} trusted={robot?.positionTrusted ?? false} points={points} pointer={pointer} path={showPath ? pathView : null} cell={cellView} />
          <SideView ws={ws} width={width} pos={pos} trusted={robot?.positionTrusted ?? false} points={points} pointer={pointer} path={showPath ? pathView : null} cell={cellView} />
          {cellView ? <CellNote view={cellView} /> : null}
          {showPath ? <PathNote view={pathView} /> : null}
          <p className="wsv-note">
            {t("workspace.note", {
              radius: formatPlain(ws.radius),
              zMin: formatPlain(ws.zMin),
              zMax: formatPlain(ws.zMax),
            })}
          </p>
        </>
      ) : ws ? (
        <p className="wsv-note">
          {t("workspace.note", { radius: formatPlain(ws.radius), zMin: formatPlain(ws.zMin), zMax: formatPlain(ws.zMax) })}
        </p>
      ) : (
        <p className="wsv-note">{t("workspace.noLimits")}</p>
      )}

      <Menu
        items={menuItems}
        open={menu != null && target != null}
        onClose={() => setMenu(null)}
        anchor={menu}
        label={t("workspace.menu.label")}
      />
    </div>
  );
}
