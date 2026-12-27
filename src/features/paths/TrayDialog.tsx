// Tray / pallet: choose three taught corners, give rows and columns, and get the list of
// every place, with the loop or a whole program that visits them. OWNER: ui-paths.
import { taskReporter } from "../../workspace/tasks";
import { useEffect, useId, useMemo, useState, type ReactNode } from "react";
import { IconAlertTriangle, IconArrowsMove, IconCurrentLocation, IconInfoCircle } from "@tabler/icons-react";
import { api } from "../../api";
import type { Point3 } from "../../api/types";
import { formatPlain } from "../../components/format";
import { useT } from "../../i18n";
import { nextPointName, pointFromPosition, taughtPoints } from "../../panels/control/points";
import { newProgramWith } from "../../panels/program/programActions";
import { isValidName, cleanName, parseNumberText } from "../../panels/variables/values";
import { useApp } from "../../store/app";
import { programInsert } from "../../store/programInsert";
import { ui, useUi } from "../../store/ui";
import { openPanel } from "../../workspace/panels";
import { Dialog } from "../../components/Dialog";
import { Segmented } from "../../components/Segmented";
import { TaskStrip } from "../../components/TaskStrip";
import { usePathRobot } from "./pathRobot";
import { CORNERS, cornersNeeded, nextCorner, positionBlock, samePlace, type Corner } from "./corners";
import { pathsUi, usePathsUi } from "./pathsUi";
import { MAX_PLACES, MAX_SIDE, outOfReach, parseCount, pitch, trayLoop, trayCorners, trayPoints, trayProblem, trayProgram, trayStart, trayValue, type TrayOrder, type TraySpec } from "./tray";
import "./paths.css";

/** `forArm`: a note shown when the robot is a six-joint arm. */
export function TrayDialog({ forArm }: { forArm?: ReactNode }) {
  const t = useT();
  const vars = useApp((s) => s.vars);
  const hasProgram = useUi((s) => s.activeProgram !== null);
  const robot = usePathRobot();
  const arm = useApp((s) => s.profiles.find((p) => p.id === robot.device?.config.profile)?.joints?.length === 6);
  const points = useMemo(() => taughtPoints(vars), [vars]);
  const ids = useId();

  // A tray the project already has is made again. Otherwise, corners taught one after the
  // other are usually the first three points.
  const [start, setStart] = useState(() => trayStart(vars));
  const [corners, setCorners] = useState<Record<Corner, string>>(() => ({
    first: start?.first ?? points[0]?.name ?? "",
    rowEnd: start?.rowEnd ?? points[1]?.name ?? "",
    lastRow: start?.lastRow ?? points[2]?.name ?? "",
  }));
  const [rows, setRows] = useState(String(start?.rows ?? 4));
  const [columns, setColumns] = useState(String(start?.columns ?? 6));
  const [order, setOrder] = useState<TrayOrder>(start?.order ?? "rows");
  const [name, setName] = useState(start?.list ?? "Tray");
  const [lift, setLift] = useState("20");
  const [busy, setBusy] = useState(false);
  // While the corners are taught the dialog makes way for the Control panel.
  const aside = usePathsUi((s) => s.aside);
  const [corner, setCorner] = useState<Corner>("first");
  const [taught, setTaught] = useState<ReadonlySet<Corner>>(new Set());
  const [teacher, setTeacher] = useState<{ id: string; name: string } | null>(null);
  // The panels are free meanwhile, so another project can be opened: this tray is not its.
  const project = useApp((s) => s.project?.path ?? null);
  const [madeIn] = useState(project);
  useEffect(() => {
    if (project !== madeIn) pathsUi.close();
  }, [project, madeIn]);

  const point = (corner: Corner): Point3 | null => points.find((p) => p.name === corners[corner])?.point ?? null;
  const rowCount = parseCount(rows);
  const columnCount = parseCount(columns);
  const liftValue = parseNumberText(lift);
  const listName = cleanName(name);
  const first = point("first");
  // One row needs no last row, one column no end of the row: the first place stands in.
  const rowEnd = columnCount === 1 ? first : point("rowEnd");
  const lastRow = rowCount === 1 ? first : point("lastRow");

  let problem: string | null = null;
  // Corners not chosen yet are the next step, not a mistake.
  let cornersMissing = false;
  let spec: TraySpec | null = null;
  if (rowCount === null) problem = t("paths.tray.problem.rows", { max: MAX_SIDE });
  else if (columnCount === null) problem = t("paths.tray.problem.columns", { max: MAX_SIDE });
  else if (!first || !rowEnd || !lastRow) {
    problem = t("paths.tray.problem.points");
    cornersMissing = true;
  }
  else {
    spec = { first, rowEnd, lastRow, rows: rowCount, columns: columnCount, order };
    const found = trayProblem(spec);
    if (found) {
      problem = t(`paths.tray.problem.${found}`, { max: found === "tooMany" ? MAX_PLACES : MAX_SIDE });
      spec = null;
    }
  }
  if (!problem && (!isValidName(listName) || listName.includes("."))) problem = t("paths.tray.problem.name");
  if (!problem && (liftValue === null || liftValue < 0)) problem = t("paths.tray.problem.lift");

  const places = useMemo(() => (spec ? trayPoints(spec) : []), [spec?.first, spec?.rowEnd, spec?.lastRow, spec?.rows, spec?.columns, spec?.order]); // eslint-disable-line react-hooks/exhaustive-deps
  const spacing = spec ? pitch(spec) : null;
  const unreachable = outOfReach(places, robot.workspace, liftValue ?? 0);
  const replaces = isValidName(listName) && Object.prototype.hasOwnProperty.call(vars, listName);

  // The programs of this tray already read the list: saving it is all that is left to do.
  const again = start !== null && listName === start.list;

  const text = { list: listName, rows: rowCount ?? 0, columns: columnCount ?? 0, lift: liftValue ?? 0 };

  const blocked = positionBlock(robot.device?.connection === "connected" ? robot.device.state.robot : null);
  const here = blocked ? null : pointFromPosition(robot.position);
  const needed = cornersNeeded(rowCount, columnCount);
  // Saves where the robot is now as a new taught point and makes it this corner.
  const teach = async (corner: Corner) => {
    if (!here || busy) return;
    const pointName = nextPointName(vars);
    setBusy(true);
    try {
      await api.setVar(pointName, here, true, robot.device?.config.id);
      setCorners((now) => ({ ...now, [corner]: pointName }));
      const done = new Set(taught).add(corner);
      setTaught(done);
      // Beside the panels the tick says it, and the next corner is up.
      if (aside) setCorner(nextCorner(needed, done) ?? corner);
      else ui.toast("success", t("paths.tray.taught", { name: pointName }));
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  // Makes way for the Control panel: the corners are taught there, one after the other.
  const teachCorners = () => {
    if (!robot.device) return;
    const { id, name } = robot.device.config;
    setTeacher({ id, name });
    setTaught(new Set());
    // From the first one on, also when the dialog had guessed points for some of them.
    setCorner(needed[0]);
    ui.setActiveDevice(id);
    pathsUi.setAside(true);
    openPanel("control");
  };

  // A name of a tray the project has brings its corners and its grid back.
  const rename = (typed: string) => {
    setName(typed);
    const known = trayStart(vars, cleanName(typed));
    if (!known) return;
    setStart(known);
    setCorners({ first: known.first, rowEnd: known.rowEnd, lastRow: known.lastRow });
    setRows(String(known.rows));
    setColumns(String(known.columns));
    setOrder(known.order);
  };

  // The corners under the names of their list, so the tray can be opened again. A variable of
  // another kind with that name is left alone.
  const saveCorners = async (made: TraySpec) => {
    const names = trayCorners(listName);
    for (const corner of CORNERS) {
      const existing = Object.prototype.hasOwnProperty.call(vars, names[corner]) ? vars[names[corner]] : null;
      if (existing && existing.value.type !== "point3") continue;
      const from = points.find((p) => p.name === corners[corner]) ?? points.find((p) => p.name === corners.first);
      await api.setVar(names[corner], { type: "point3", value: made[corner] }, true, from?.taughtBy);
    }
  };

  const save = async (then: "list" | "insert" | "program") => {
    if (problem || !spec || busy) return;
    setBusy(true);
    try {
      const record = taskReporter();
      await saveCorners(spec);
      await api.setVar(listName, trayValue(places), true);
      record("traySaved", listName);
      if (then === "insert") {
        if (programInsert.insertLine(trayLoop(t, text))) {
          openPanel("program");
          ui.toast("success", t("paths.tray.inserted"), `#${listName}`);
        } else ui.toast("warning", t("paths.tray.saved", { name: listName, n: places.length }), t("paths.tray.insert.none"));
      } else if (then === "program") {
        const made = await newProgramWith(t("paths.tray.programName"), (robot) => trayProgram(t, text, robot?.id));
        if (!made) return;
        openPanel("program");
        ui.toast("success", t("paths.tray.saved", { name: listName, n: places.length }));
      } else {
        ui.toast("success", t("paths.tray.saved", { name: listName, n: places.length }));
      }
      pathsUi.close();
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  if (aside) {
    const all = nextCorner(needed, taught) === null;
    const again = here?.type === "point3" && needed.some((c) => {
      const at = c !== corner && taught.has(c) ? point(c) : null;
      return at !== null && samePlace(at, here.value);
    });
    // The corners of one tray come from one robot.
    const other = teacher !== null && robot.device?.config.id !== teacher.id;
    const reason = other ? t("paths.tray.teach.robot", { name: teacher.name }) : blocked ? t(blocked) : again ? t("paths.tray.teach.move") : null;
    const step = all ? t("paths.tray.teach.done") : `${t(`paths.tray.corner.${corner}`)} · ${reason ?? t(`paths.tray.corner.${corner}.hint`)}`;
    return (
      <TaskStrip className="pt-strip" label={t("paths.tray.title")}>
        <p className="pt-strip-text" role="status" title={step}>
          {step}
        </p>
        <Segmented<Corner>
          label={t("paths.tray.teach")}
          value={corner}
          onChange={setCorner}
          options={needed.map((c) => ({
            value: c,
            label: `${CORNERS.indexOf(c) + 1}${taught.has(c) ? " ✓" : ""}`,
            title: t(`paths.tray.corner.${c}`),
          }))}
        />
        <button
          type="button"
          className={all ? "btn" : "btn primary"}
          onClick={() => void teach(corner)}
          disabled={busy || !here || reason !== null}
          title={reason ?? t("paths.tray.here.hint")}
        >
          <IconCurrentLocation size={16} aria-hidden />
          {t("paths.tray.here")}
        </button>
        <button type="button" className={all ? "btn primary" : "btn"} onClick={() => pathsUi.setAside(false)} disabled={busy}>
          {t("paths.tray.teach.back")}
        </button>
      </TaskStrip>
    );
  }

  return (
    <Dialog
      open
      title={t("paths.tray.title")}
      onClose={pathsUi.close}
      busy={busy}
      width={720}
      className="pt-dialog"
      footer={
        <>
          <button type="button" className="btn" onClick={pathsUi.close} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className={again ? "btn primary" : "btn"} onClick={() => void save("list")} disabled={busy || problem !== null}>
            {t("paths.tray.save")}
          </button>
          <button
            type="button"
            className="btn"
            onClick={() => void save("insert")}
            disabled={busy || problem !== null || !hasProgram}
            title={hasProgram ? t("paths.tray.insert.hint") : t("paths.tray.insert.none")}
          >
            {t("paths.tray.insert")}
          </button>
          <button type="button" className={again ? "btn" : "btn primary"} onClick={() => void save("program")} disabled={busy || problem !== null}>
            {t("paths.tray.program")}
          </button>
        </>
      }
    >
      {arm && forArm}
      <p className="pt-intro">{t("paths.tray.intro")}</p>
      {robot.device && (
        <button type="button" className={cornersMissing ? "btn primary pt-teach" : "btn pt-teach"} onClick={teachCorners} disabled={busy} data-autofocus>
          <IconArrowsMove size={16} aria-hidden />
          {t("paths.tray.teach")}
        </button>
      )}
      {points.length === 0 && !here ? (
        <div className="ws-note warn">
          <IconInfoCircle size={16} aria-hidden />
          <span>{t("paths.tray.noPoints")}</span>
        </div>
      ) : (
        <div className="pt-columns">
          <div className="pt-form">
            {CORNERS.map((corner, index) => {
              const unused = (corner === "rowEnd" && columnCount === 1) || (corner === "lastRow" && rowCount === 1);
              const chosen = point(corner);
              return (
                <div className="field" key={corner}>
                  <label htmlFor={`${ids}-${corner}`}>
                    <span className="pt-corner-mark" data-corner={corner} aria-hidden>
                      {index + 1}
                    </span>
                    {t(`paths.tray.corner.${corner}`)} <span className="muted">· {t(`paths.tray.corner.${corner}.hint`)}</span>
                  </label>
                  <div className="pt-corner-pick">
                    <select
                      id={`${ids}-${corner}`}
                      className="select"
                      value={unused ? "" : corners[corner]}
                      disabled={unused}
                      onChange={(e) => setCorners((now) => ({ ...now, [corner]: e.target.value }))}
                    >
                      <option value="">{t("paths.tray.choose")}</option>
                      {points.map((p) => (
                        <option key={p.name} value={p.name}>
                          {p.name}
                        </option>
                      ))}
                    </select>
                    <button
                      type="button"
                      className="btn sm"
                      onClick={() => void teach(corner)}
                      disabled={unused || busy || !here}
                      title={t(blocked ?? "paths.tray.here.hint")}
                    >
                      <IconCurrentLocation size={15} aria-hidden />
                      {t("paths.tray.here")}
                    </button>
                  </div>
                  <span className="pt-coords mono">
                    {chosen && !unused ? `X${formatPlain(chosen.x, 2)} Y${formatPlain(chosen.y, 2)} Z${formatPlain(chosen.z, 2)}` : " "}
                  </span>
                </div>
              );
            })}
            <div className="pt-row">
              <div className="field">
                <label htmlFor={`${ids}-rows`}>{t("paths.tray.rows")}</label>
                <input id={`${ids}-rows`} className="input" inputMode="numeric" autoComplete="off" value={rows} onChange={(e) => setRows(e.target.value)} />
              </div>
              <div className="field">
                <label htmlFor={`${ids}-columns`}>{t("paths.tray.columns")}</label>
                <input
                  id={`${ids}-columns`}
                  className="input"
                  inputMode="numeric"
                  autoComplete="off"
                  value={columns}
                  onChange={(e) => setColumns(e.target.value)}
                />
              </div>
            </div>
            <div className="field">
              <span className="label">{t("paths.tray.order")}</span>
              <Segmented<TrayOrder>
                label={t("paths.tray.order")}
                value={order}
                onChange={setOrder}
                options={[
                  { value: "rows", label: t("paths.tray.order.rows") },
                  { value: "snake", label: t("paths.tray.order.snake") },
                ]}
              />
            </div>
            <div className="pt-row">
              <div className="field">
                <label htmlFor={`${ids}-name`}>{t("paths.tray.name")}</label>
                <input id={`${ids}-name`} className="input mono" autoComplete="off" spellCheck={false} value={name} onChange={(e) => rename(e.target.value)} />
              </div>
              <div className="field">
                <label htmlFor={`${ids}-lift`}>{t("paths.tray.lift")}</label>
                <input id={`${ids}-lift`} className="input" inputMode="decimal" autoComplete="off" value={lift} onChange={(e) => setLift(e.target.value)} />
              </div>
            </div>
          </div>

          <div className="pt-side">
            <TrayPreview places={places} spec={spec} label={t("paths.tray.preview")} />
            <p className="pt-facts" role="status">
              {spec && spacing
                ? [
                    t("paths.tray.summary", { n: places.length }),
                    spacing.column !== null ? t("paths.tray.pitch.column", { mm: formatPlain(spacing.column, 2) }) : null,
                    spacing.row !== null ? t("paths.tray.pitch.row", { mm: formatPlain(spacing.row, 2) }) : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")
                : " "}
            </p>
            {cornersMissing ? (
              <div className="ws-note">
                <IconInfoCircle size={16} aria-hidden />
                <span>{t("paths.tray.problem.points")}</span>
              </div>
            ) : problem ? (
              <div className="ws-field-error" role="alert">
                {problem}
              </div>
            ) : null}
            {!problem && unreachable > 0 ? (
              <div className="ws-note warn">
                <IconAlertTriangle size={16} aria-hidden />
                <span>{t("paths.tray.warn.reach", { n: unreachable })}</span>
              </div>
            ) : null}
            {!problem && replaces ? (
              <div className="ws-note">
                <IconInfoCircle size={16} aria-hidden />
                <span>{t("paths.tray.warn.replace", { name: listName })}</span>
              </div>
            ) : null}
          </div>
        </div>
      )}
    </Dialog>
  );
}

const VIEW = 280;
const PAD = 26;

/** The places from above (X to the right, Y up), joined in the order they are visited. */
function TrayPreview({ places, spec, label }: { places: Point3[]; spec: TraySpec | null; label: string }) {
  if (!spec || places.length === 0) return <div className="pt-preview pt-preview-empty" role="img" aria-label={label} />;
  let [minX, maxX, minY, maxY] = [Infinity, -Infinity, Infinity, -Infinity];
  for (const p of places) {
    minX = Math.min(minX, p.x);
    maxX = Math.max(maxX, p.x);
    minY = Math.min(minY, p.y);
    maxY = Math.max(maxY, p.y);
  }
  const span = Math.max(maxX - minX, maxY - minY, 1);
  const scale = (VIEW - 2 * PAD) / span;
  const at = (p: Point3): [number, number] => [
    VIEW / 2 + (p.x - (minX + maxX) / 2) * scale,
    VIEW / 2 - (p.y - (minY + maxY) / 2) * scale,
  ];
  const line = places.map((p, i) => `${i === 0 ? "M" : "L"}${at(p).map((v) => v.toFixed(1)).join(" ")}`).join(" ");
  // Numbers only while there is room for them.
  const numbered = places.length <= 60;
  // Places as large as fits between neighbours.
  const { column, row } = pitch(spec);
  const radius = Math.max(2, Math.min(9, (scale * Math.min(column ?? span, row ?? span)) / 2.6));
  const corners: [Corner, Point3][] = [
    ["first", spec.first],
    ["rowEnd", spec.rowEnd],
    ["lastRow", spec.lastRow],
  ];
  return (
    <svg className="pt-preview" width={VIEW} height={VIEW} viewBox={`0 0 ${VIEW} ${VIEW}`} role="img" aria-label={label}>
      <path d={line} className="pt-preview-order" />
      {places.map((p, i) => {
        const [x, y] = at(p);
        return (
          <g key={i} className={i === 0 ? "pt-place is-first" : "pt-place"}>
            <circle cx={x} cy={y} r={radius} />
            {numbered && radius >= 6 ? (
              <text x={x} y={y + 3} textAnchor="middle">
                {i + 1}
              </text>
            ) : null}
          </g>
        );
      })}
      {corners.map(([corner, p], index) => {
        if ((corner === "rowEnd" && spec.columns === 1) || (corner === "lastRow" && spec.rows === 1)) return null;
        const [x, y] = at(p);
        return (
          <g key={corner} className="pt-corner" data-corner={corner}>
            <circle cx={x} cy={y} r={radius + 3.5} />
            <text x={x + radius + 6} y={y - radius - 4}>
              {index + 1}
            </text>
          </g>
        );
      })}
    </svg>
  );
}
