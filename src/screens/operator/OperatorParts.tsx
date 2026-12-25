// The parts of the operator screen the engineer chooses: values, settings the operator may
// change, a camera picture, messages from the programs, and the devices. OWNER: ui-operator.
import { useEffect, useRef, useState } from "react";
import { parseNumber, errorText } from "../../components/format";
import { IconMinus, IconPlus } from "@tabler/icons-react";
import { referenceBlock } from "../../api/motionReadiness";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { DeviceInfo, OperatorInput, OperatorValue, ProgramId, VisionFrame, VisionJob, WorkerOutput } from "../../api/types";
import { clockTime } from "../../components/platform";
import { getLanguage, useT } from "../../i18n";
import { outputBuffer } from "../../store/buffers";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { Picture } from "../../panels/vision/Picture";
import { inputProblem, nudgeInput, showValue } from "./model";

// ── devices ──

function deviceNote(d: DeviceInfo, requireHome: boolean): { key: string; tone: string } {
  if (d.connection === "lost") return { key: "op.device.lost", tone: "bad" };
  if (d.connection === "connecting" || d.connection === "identifying") return { key: "op.device.connecting", tone: "warn" };
  if (d.connection !== "connected") return { key: "op.device.off", tone: "idle" };
  const robot = d.state.robot;
  const block = robot && referenceBlock(robot.homed, robot.stopped, requireHome);
  if (block === "homing") return { key: "op.homing", tone: "warn" };
  if (block) return { key: "op.device.notHomed", tone: "warn" };
  return { key: "op.device.ready", tone: "ok" };
}

export function DeviceChips({ devices }: { devices: DeviceInfo[] }) {
  const t = useT();
  const requireHome = useApp((s) => s.settings?.safety.requireHome ?? true);
  if (devices.length === 0) return null;
  return (
    <ul className="op-devices">
      {devices.map((d) => {
        const note = deviceNote(d, requireHome);
        return (
          <li key={d.config.id} className="op-chip" data-tone={note.tone}>
            <span className="op-dot" aria-hidden />
            <span className="op-chip-name">{d.config.name}</span>
            <span className="op-chip-note">{t(note.key)}</span>
          </li>
        );
      })}
    </ul>
  );
}

// ── values ──

export function ValuesCard({ values }: { values: OperatorValue[] }) {
  const t = useT();
  const vars = useApp((s) => s.vars);
  if (values.length === 0) return null;
  const locale = getLanguage();
  return (
    <section className="op-card">
      <h2 className="op-card-title">{t("op.values")}</h2>
      <div className="op-metrics">
        {values.map((v) => (
          <div key={v.var} className="op-metric">
            <span className="op-metric-label">{v.label || v.var}</span>
            <span className="op-metric-value">{showValue(vars[v.var]?.value, v.unit, locale)}</span>
          </div>
        ))}
      </div>
    </section>
  );
}

// ── values the operator may change ──

export function InputsCard({ inputs }: { inputs: OperatorInput[] }) {
  const t = useT();
  if (inputs.length === 0) return null;
  return (
    <section className="op-card">
      <h2 className="op-card-title">{t("op.inputs")}</h2>
      {inputs.map((input) => (
        <InputRow key={input.var} input={input} />
      ))}
    </section>
  );
}

function InputRow({ input }: { input: OperatorInput }) {
  const t = useT();
  const current = useApp((s) => s.vars[input.var]?.value);
  const shown = current?.type === "number" ? String(current.value) : "";
  const [text, setText] = useState(shown);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const editing = useRef(false);

  // Follow the variable while nobody is typing (a program may change it).
  useEffect(() => {
    if (!editing.current) setText(shown);
  }, [shown]);

  const name = input.label || input.var;
  /** − and +: a finger changes the value without typing; Set still sends it. */
  const nudge = (dir: 1 | -1) => {
    editing.current = true;
    setText((now) => nudgeInput(input, now, dir));
    setError(null);
  };
  const apply = async () => {
    const value = parseNumber(text) ?? Number.NaN;
    const problem = inputProblem(input, value);
    if (problem) {
      setError(
        problem === "range"
          ? t("op.input.outOfRange", { min: input.min, max: input.max })
          : t("op.input.step", { min: input.min, step: input.step ?? 1 }),
      );
      return;
    }
    setBusy(true);
    try {
      await api.operatorSetValue(input.var, value);
      editing.current = false;
      setError(null);
      ui.toast("success", t("op.input.saved", { name, value: `${value}${input.unit ? ` ${input.unit}` : ""}` }));
    } catch (e) {
      setError(errorText(toApiError(e), t));
    } finally {
      setBusy(false);
    }
  };

  return (
    <form
      className="op-input"
      onSubmit={(e) => {
        e.preventDefault();
        void apply();
      }}
    >
      <label className="op-input-label" htmlFor={`op-in-${input.var}`}>
        {name}
        <span className="op-input-range">{t("op.input.range", { min: input.min, max: input.max })}</span>
      </label>
      <div className="op-stepper">
        <button
          type="button"
          className="op-step-key"
          disabled={busy}
          aria-label={t("op.input.less", { name })}
          title={t("op.input.less", { name })}
          onClick={() => nudge(-1)}
        >
          <IconMinus size={20} aria-hidden />
        </button>
        <input
          id={`op-in-${input.var}`}
          className="op-input-field"
          inputMode="decimal"
          value={text}
          disabled={busy}
          aria-invalid={error !== null}
          onChange={(e) => {
            editing.current = true;
            setText(e.target.value);
            setError(null);
          }}
        />
        <button
          type="button"
          className="op-step-key"
          disabled={busy}
          aria-label={t("op.input.more", { name })}
          title={t("op.input.more", { name })}
          onClick={() => nudge(1)}
        >
          <IconPlus size={20} aria-hidden />
        </button>
      </div>
      {input.unit && <span className="op-input-unit">{input.unit}</span>}
      <button type="submit" className="op-input-btn" disabled={busy || text === shown}>
        {t("op.input.set")}
      </button>
      {error && (
        <div className="op-input-error" role="alert">
          {error}
        </div>
      )}
    </form>
  );
}

// ── camera ──

const CAMERA_PAUSE = 700;
const CAMERA_WIDTH = 640;

export function CameraCard({ job }: { job: string }) {
  const t = useT();
  const [info, setInfo] = useState<VisionJob | null | undefined>(undefined);
  const [frame, setFrame] = useState<VisionFrame | null>(null);
  const [error, setError] = useState<string | null>(null);
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);

  useEffect(() => {
    let stopped = false;
    api
      .visionState()
      .then((state) => !stopped && setInfo(state.jobs.find((j) => j.id === job) ?? null))
      .catch(() => !stopped && setInfo(null));
    return () => {
      stopped = true;
    };
  }, [job]);

  useEffect(() => {
    const el = box.current;
    if (!el) return;
    const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
    observer.observe(el);
    return () => observer.disconnect();
  }, [info]);

  useEffect(() => {
    // A job without a camera has nothing to show: the card says so in words, not the core's.
    if (!info?.camera) return;
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const tick = async () => {
      if (stopped) return;
      if (document.hidden) {
        timer = setTimeout(tick, CAMERA_PAUSE);
        return;
      }
      try {
        const next = await api.visionFrame(job, { maxWidth: CAMERA_WIDTH });
        if (stopped) return;
        setFrame(next);
        setError(null);
      } catch (e) {
        if (stopped) return;
        setError(errorText(toApiError(e), t));
      }
      timer = setTimeout(tick, CAMERA_PAUSE);
    };
    void tick();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [info, job]);

  return (
    <section className="op-card">
      <h2 className="op-card-title">{info?.name ? `${t("op.camera")} · ${info.name}` : t("op.camera")}</h2>
      {info === null ? (
        <p className="op-muted">{t("op.camera.missing")}</p>
      ) : info && !info.camera ? (
        <p className="op-muted">{t("op.camera.noCamera")}</p>
      ) : (
        <div ref={box} className="op-camera">
          {frame && width > 0 ? (
            <Picture
              frame={frame}
              parts={info?.parts ?? []}
              found={frame.found}
              region={null}
              markers={[]}
              pending={null}
              mode="none"
              size={{ width, height: (width * frame.height) / frame.width }}
            />
          ) : (
            <p className="op-muted">{error ?? t("op.camera.none")}</p>
          )}
        </div>
      )}
    </section>
  );
}

// ── messages ──

const MESSAGE_LINES = 6;

/** The last lines the programs printed, newest first (read once a second). */
export function MessagesCard({ programs }: { programs: ProgramId[] }) {
  const t = useT();
  const [lines, setLines] = useState<WorkerOutput[]>([]);
  const key = programs.join("|");
  useEffect(() => {
    const read = () => {
      const all = programs.flatMap((id) => outputBuffer(id).all().slice(-MESSAGE_LINES));
      all.sort((a, b) => b.ts - a.ts);
      setLines(all.slice(0, MESSAGE_LINES));
    };
    read();
    const timer = setInterval(read, 1000);
    return () => clearInterval(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [key]);
  return (
    <section className="op-card">
      <h2 className="op-card-title">{t("op.messages")}</h2>
      {lines.length === 0 ? (
        <p className="op-muted">{t("op.messages.none")}</p>
      ) : (
        <ul className="op-messages">
          {lines.map((line, n) => (
            <li key={`${line.ts}-${n}`} data-level={line.level}>
              <span className="op-msg-time">{clockTime(line.ts)}</span>
              <span className="op-msg-text">{line.text}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}
