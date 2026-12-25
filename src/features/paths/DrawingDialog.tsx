// Draw from SVG / DXF: choose a drawing, place it inside the robot's reach, and get a
// program of straight moves for a pen, a glue valve or a laser. OWNER: ui-paths.
import { useId, useMemo, useRef, useState, type ChangeEvent } from "react";
import { IconAlertTriangle, IconFileVector, IconInfoCircle } from "@tabler/icons-react";
import type { Workspace } from "../../api/types";
import { formatPlain } from "../../components/format";
import { useT } from "../../i18n";
import { pickPositions, vacuumLines } from "../../panels/program/examples";
import { newProgramWith } from "../../panels/program/programActions";
import { parseNumberText } from "../../panels/variables/values";
import { ui } from "../../store/ui";
import { openPanel } from "../../workspace/panels";
import { Dialog } from "../../components/Dialog";
import { Segmented } from "../../components/Segmented";
import { MAX_POINTS, drawingKind, drawingProgram, drawingReach, drawingSeconds, drawingStats, parseDrawing } from "./drawing";
import { naturalSize, placeDrawing, type Drawing, type Pt } from "./geometry";
import { usePathRobot } from "./pathRobot";
import { pathsUi } from "./pathsUi";
import "./paths.css";

const MAX_FILE_MB = 8;

interface Loaded {
  name: string;
  drawing: Drawing;
  size: { width: number; height: number };
}

type ToolMode = "pen" | "switch";

/** A program name from a file name: without the folder and the ending. */
function baseName(file: string): string {
  const name = file.replace(/^.*[\\/]/, "").replace(/\.[A-Za-z0-9]+$/, "").replace(/\s+/g, " ").trim();
  return name.slice(0, 40);
}

export function DrawingDialog() {
  const t = useT();
  const robot = usePathRobot();
  const ws = robot.workspace;
  const ids = useId();
  const input = useRef<HTMLInputElement>(null);
  const defaults = pickPositions(ws);

  const [file, setFile] = useState<Loaded | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [width, setWidth] = useState("");
  const [centerX, setCenterX] = useState("0");
  const [centerY, setCenterY] = useState("0");
  const [rotation, setRotation] = useState("0");
  const [detail, setDetail] = useState("0.2");
  const [drawZ, setDrawZ] = useState(() => formatPlain(defaults.partZ, 2));
  const [lift, setLift] = useState("5");
  const [drawSpeed, setDrawSpeed] = useState("40");
  const [travelSpeed, setTravelSpeed] = useState("150");
  const [tool, setTool] = useState<ToolMode>("pen");
  const [belt, setBelt] = useState(false);
  const [beltX, setBeltX] = useState("0");
  const [beltY, setBeltY] = useState("20");
  const [busy, setBusy] = useState(false);

  const choose = async (e: ChangeEvent<HTMLInputElement>) => {
    const picked = e.target.files?.[0];
    e.target.value = "";
    if (!picked) return;
    setError(null);
    if (picked.size > MAX_FILE_MB * 1024 * 1024) {
      setError(t("paths.draw.error.big", { mb: MAX_FILE_MB }));
      return;
    }
    try {
      const text = await picked.text();
      const kind = drawingKind(picked.name, text);
      if (!kind) {
        setError(t("paths.draw.error.kind"));
        return;
      }
      const drawing = parseDrawing(kind, text);
      const size = naturalSize(drawing);
      if (drawing.paths.length === 0 || !size || !(Math.max(size.width, size.height) > 0)) {
        setFile(null);
        setError(t("paths.draw.error.empty"));
        return;
      }
      setFile({ name: picked.name, drawing, size });
      // As drawn when that fits the robot; otherwise as large as the reach takes it.
      const widest = size.width > 0 ? size.width : size.height;
      const room = ws ? ws.radius * 1.2 : Infinity;
      const fit = Math.max(size.width, size.height) <= room ? widest : (widest * room) / Math.max(size.width, size.height);
      setWidth(formatPlain(fit, 1));
    } catch (e) {
      setFile(null);
      setError(t("paths.draw.error.read", { reason: e instanceof Error ? e.message : String(e) }));
    }
  };

  const numbers = {
    width: parseNumberText(width),
    centerX: parseNumberText(centerX),
    centerY: parseNumberText(centerY),
    rotation: parseNumberText(rotation),
    detail: parseNumberText(detail),
    drawZ: parseNumberText(drawZ),
    lift: parseNumberText(lift),
    drawSpeed: parseNumberText(drawSpeed),
    travelSpeed: parseNumberText(travelSpeed),
    beltX: belt ? parseNumberText(beltX) : 0,
    beltY: belt ? parseNumberText(beltY) : 0,
  };
  let problem: string | null = null;
  if (Object.values(numbers).some((value) => value === null)) problem = t("paths.draw.problem.number");
  else if (!(numbers.width! > 0)) problem = t("paths.draw.problem.width");
  else if (numbers.detail! < 0.01 || numbers.detail! > 10) problem = t("paths.draw.problem.detail");
  else if (numbers.lift! < 0) problem = t("paths.draw.problem.lift");
  else if (!(numbers.drawSpeed! > 0) || !(numbers.travelSpeed! > 0)) problem = t("paths.draw.problem.speed");

  const placeable = file !== null && numbers.width !== null && numbers.width > 0 && numbers.centerX !== null && numbers.centerY !== null && numbers.rotation !== null && numbers.detail !== null && numbers.detail >= 0.01 && numbers.detail <= 10;
  const strokes = useMemo<Pt[][]>(
    () =>
      placeable && file
        ? placeDrawing(file.drawing, {
            width: numbers.width!,
            centerX: numbers.centerX!,
            centerY: numbers.centerY!,
            rotation: numbers.rotation!,
            detail: numbers.detail!,
          })
        : [],
    [placeable, file, numbers.width, numbers.centerX, numbers.centerY, numbers.rotation, numbers.detail], // eslint-disable-line react-hooks/exhaustive-deps
  );
  const stats = useMemo(() => drawingStats(strokes), [strokes]);
  const travelZ = (numbers.drawZ ?? 0) + (numbers.lift ?? 0);
  const reach = drawingReach(strokes, ws, numbers.drawZ ?? 0, travelZ);
  const seconds = drawingSeconds(stats, numbers.drawSpeed ?? 0, numbers.travelSpeed ?? 0, numbers.lift ?? 0);
  const carry = belt ? seconds * Math.hypot(numbers.beltX ?? 0, numbers.beltY ?? 0) : 0;
  const tooMany = stats.points > MAX_POINTS;
  const lines = vacuumLines(robot.tools);
  const height = file && numbers.width ? (numbers.width * file.size.height) / (file.size.width > 0 ? file.size.width : file.size.height) : null;

  const time =
    seconds >= 60
      ? t("paths.time.min", { m: Math.floor(seconds / 60), s: Math.round(seconds % 60) })
      : t("paths.time.s", { s: Math.max(1, Math.round(seconds)) });
  const ready = file !== null && problem === null && strokes.length > 0 && !tooMany;

  const create = async () => {
    if (!ready || !file || busy) return;
    setBusy(true);
    try {
      let source = "";
      const write = (robot?: string) => (source = drawingProgram(t, strokes, {
        robot,
        source: file.name.replace(/[\r\n;]/g, " "),
        drawZ: numbers.drawZ!,
        travelZ,
        drawSpeed: numbers.drawSpeed!,
        travelSpeed: numbers.travelSpeed!,
        tool: tool === "switch" ? lines : null,
        belt: belt ? { x: numbers.beltX!, y: numbers.beltY! } : null,
      }));
      const made = await newProgramWith(baseName(file.name) || t("paths.draw.programName"), (robot) => write(robot?.id));
      if (!made) return;
      openPanel("program");
      ui.toast("success", t("paths.draw.created", { name: made.name || made.id, n: source.split("\n").length }));
      pathsUi.close();
    } finally {
      setBusy(false);
    }
  };

  const number = (key: string, value: string, set: (next: string) => void, mode: "decimal" | "numeric" = "decimal") => (
    <div className="field">
      <label htmlFor={`${ids}-${key}`}>{t(`paths.draw.${key}`)}</label>
      <input id={`${ids}-${key}`} className="input" inputMode={mode} autoComplete="off" value={value} onChange={(e) => set(e.target.value)} />
    </div>
  );

  return (
    <Dialog
      open
      title={t("paths.draw.title")}
      onClose={pathsUi.close}
      busy={busy}
      width={820}
      className="pt-dialog"
      footer={
        <>
          <button type="button" className="btn" onClick={pathsUi.close} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void create()} disabled={busy || !ready}>
            {t("paths.draw.create")}
          </button>
        </>
      }
    >
      <p className="pt-intro">{t("paths.draw.intro")}</p>
      <div className="pt-file">
        <input ref={input} type="file" accept=".svg,.dxf,image/svg+xml" hidden onChange={(e) => void choose(e)} />
        <button type="button" className={file ? "btn" : "btn primary"} data-autofocus onClick={() => input.current?.click()}>
          <IconFileVector size={16} aria-hidden />
          {t(file ? "paths.draw.change" : "paths.draw.choose")}
        </button>
        {file ? (
          <span className="pt-file-name">
            <strong className="selectable">{file.name}</strong>
            <span className="muted">
              {t("paths.draw.natural", { w: formatPlain(file.size.width, 1), h: formatPlain(file.size.height, 1) })}
            </span>
          </span>
        ) : (
          <span className="muted">{t("paths.draw.file.hint")}</span>
        )}
      </div>
      {error ? (
        <div className="ws-note bad" role="alert">
          <IconAlertTriangle size={16} aria-hidden />
          <span>{error}</span>
        </div>
      ) : null}

      {file ? (
        <div className="pt-columns">
          <div className="pt-form">
            <h3 className="pt-group">{t("paths.draw.group.place")}</h3>
            <div className="pt-row">
              {number("width", width, setWidth)}
              <div className="field">
                <span className="label">{height !== null ? t("paths.draw.height", { mm: formatPlain(height, 1) }) : " "}</span>
                <button
                  type="button"
                  className="btn"
                  onClick={() => setWidth(formatPlain(file.size.width > 0 ? file.size.width : file.size.height, 1))}
                >
                  {t("paths.draw.natural.use")}
                </button>
              </div>
            </div>
            <div className="pt-row pt-row-3">
              {number("centerX", centerX, setCenterX)}
              {number("centerY", centerY, setCenterY)}
              {number("rotation", rotation, setRotation)}
            </div>
            <div className="field">
              <label htmlFor={`${ids}-detail`}>{t("paths.draw.detail")}</label>
              <input id={`${ids}-detail`} className="input pt-short" inputMode="decimal" autoComplete="off" value={detail} onChange={(e) => setDetail(e.target.value)} />
              <span className="ws-hint">{t("paths.draw.detail.hint")}</span>
            </div>

            <h3 className="pt-group">{t("paths.draw.group.motion")}</h3>
            <div className="pt-row">
              {number("drawZ", drawZ, setDrawZ)}
              {number("lift", lift, setLift)}
            </div>
            <button
              type="button"
              className="btn sm pt-use-z"
              disabled={!robot.position}
              title={robot.position ? undefined : t("paths.draw.useZ.none")}
              onClick={() => robot.position && setDrawZ(formatPlain(robot.position.z, 2))}
            >
              {t("paths.draw.useZ")}
              {robot.position ? ` (Z${formatPlain(robot.position.z, 2)})` : ""}
            </button>
            <div className="pt-row">
              {number("drawSpeed", drawSpeed, setDrawSpeed)}
              {number("travelSpeed", travelSpeed, setTravelSpeed)}
            </div>
            <div className="field">
              <span className="label">{t("paths.draw.tool")}</span>
              <Segmented<ToolMode>
                label={t("paths.draw.tool")}
                value={tool}
                onChange={setTool}
                options={[
                  { value: "pen", label: t("paths.draw.tool.pen") },
                  { value: "switch", label: t("paths.draw.tool.switch") },
                ]}
              />
              {tool === "switch" ? <span className="ws-hint">{t("paths.draw.tool.switch.hint", { on: lines.on, off: lines.off })}</span> : null}
            </div>
            <label className="ws-check">
              <input type="checkbox" checked={belt} onChange={(e) => setBelt(e.target.checked)} />
              <span>
                {t("paths.draw.belt")}
                <span className="ws-hint pt-block">{t("paths.draw.belt.hint")}</span>
              </span>
            </label>
            {belt ? (
              <div className="pt-row">
                {number("beltX", beltX, setBeltX)}
                {number("beltY", beltY, setBeltY)}
              </div>
            ) : null}
          </div>

          <div className="pt-side">
            <DrawingPreview strokes={strokes} ws={ws} label={t("paths.draw.preview")} />
            <p className="pt-facts" role="status">
              {strokes.length > 0
                ? t("paths.draw.stats", { strokes: stats.strokes, points: stats.points, mm: Math.round(stats.drawn), time })
                : " "}
            </p>
            {problem ? (
              <div className="ws-field-error" role="alert">
                {problem}
              </div>
            ) : null}
            {tooMany ? <Note kind="bad" text={t("paths.draw.warn.many", { n: stats.points, max: MAX_POINTS })} /> : null}
            {reach.outside > 0 && ws ? (
              <Note kind="warn" text={t("paths.draw.warn.reach", { n: reach.outside, radius: formatPlain(ws.radius) })} />
            ) : null}
            {reach.height && ws ? (
              <Note kind="warn" text={t("paths.draw.warn.height", { zMin: formatPlain(ws.zMin), zMax: formatPlain(ws.zMax) })} />
            ) : null}
            {belt && !problem ? <Note kind="info" text={`${t("paths.draw.belt.carry", { mm: Math.round(carry) })} ${t("paths.draw.warn.belt")}`} /> : null}
            {!ws ? <Note kind="info" text={t("paths.draw.warn.noRobot")} /> : null}
            {Object.entries(file.drawing.skipped).map(([kind, n]) => (
              <Note key={kind} kind="info" text={t(`paths.draw.skipped.${kind}`, { n })} />
            ))}
          </div>
        </div>
      ) : null}
    </Dialog>
  );
}

function Note({ kind, text }: { kind: "info" | "warn" | "bad"; text: string }) {
  return (
    <div className={kind === "info" ? "ws-note" : `ws-note ${kind}`}>
      {kind === "info" ? <IconInfoCircle size={16} aria-hidden /> : <IconAlertTriangle size={16} aria-hidden />}
      <span>{text}</span>
    </div>
  );
}

const VIEW = 320;
const PAD = 14;

/** The strokes from above inside the reach circle; moves between strokes are dashed. */
function DrawingPreview({ strokes, ws, label }: { strokes: Pt[][]; ws: Workspace | null; label: string }) {
  let extent = ws ? ws.radius : 1;
  let [cx, cy] = [0, 0];
  if (!ws) {
    let [minX, maxX, minY, maxY] = [Infinity, -Infinity, Infinity, -Infinity];
    for (const stroke of strokes) {
      for (const [x, y] of stroke) {
        minX = Math.min(minX, x);
        maxX = Math.max(maxX, x);
        minY = Math.min(minY, y);
        maxY = Math.max(maxY, y);
      }
    }
    if (strokes.length > 0) {
      cx = (minX + maxX) / 2;
      cy = (minY + maxY) / 2;
      extent = Math.max(maxX - minX, maxY - minY, 1) / 2;
    }
  } else {
    // Keep what lies outside the reach in the picture, so it can be seen and moved back.
    for (const stroke of strokes) for (const [x, y] of stroke) extent = Math.max(extent, Math.abs(x), Math.abs(y));
    extent = Math.min(extent, ws.radius * 2.5);
  }
  const scale = (VIEW - 2 * PAD) / (2 * extent);
  const at = ([x, y]: Pt): string => `${(VIEW / 2 + (x - cx) * scale).toFixed(1)} ${(VIEW / 2 - (y - cy) * scale).toFixed(1)}`;
  const drawn = strokes.map((stroke) => stroke.map((p, i) => `${i === 0 ? "M" : "L"}${at(p)}`).join("")).join("");
  const travel = strokes
    .slice(1)
    .map((stroke, i) => `M${at(strokes[i][strokes[i].length - 1])}L${at(stroke[0])}`)
    .join("");
  const start = strokes[0]?.[0];
  return (
    <svg className="pt-preview" width={VIEW} height={VIEW} viewBox={`0 0 ${VIEW} ${VIEW}`} role="img" aria-label={label}>
      {ws ? (
        <>
          <circle cx={VIEW / 2} cy={VIEW / 2} r={ws.radius * scale} className="pt-reach" />
          <line x1={VIEW / 2 - ws.radius * scale} y1={VIEW / 2} x2={VIEW / 2 + ws.radius * scale} y2={VIEW / 2} className="pt-axis" />
          <line x1={VIEW / 2} y1={VIEW / 2 - ws.radius * scale} x2={VIEW / 2} y2={VIEW / 2 + ws.radius * scale} className="pt-axis" />
          <text x={VIEW / 2 + ws.radius * scale - 2} y={VIEW / 2 - 4} textAnchor="end" className="pt-axis-label">
            +X
          </text>
          <text x={VIEW / 2 + 4} y={VIEW / 2 - ws.radius * scale + 11} className="pt-axis-label">
            +Y
          </text>
        </>
      ) : null}
      <path d={travel} className="pt-travel" />
      <path d={drawn} className="pt-stroke" />
      {start ? <circle cx={at(start).split(" ")[0]} cy={at(start).split(" ")[1]} r={3.5} className="pt-start" /> : null}
    </svg>
  );
}
