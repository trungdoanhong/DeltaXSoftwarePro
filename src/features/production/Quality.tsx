// The parts programs wrote down in a period (`logPart`): pass and fail, why parts failed,
// the spread of each value measured (with Cpk), every part with its code's text, the
// pictures of failed parts, and a search for a code's text over the whole journal.
// OWNER: ui-production.
import { IconPhoto, IconSearch } from "@tabler/icons-react";
import { useState } from "react";
import { api } from "../../api";
import type { MeasureStat, ProductionPart, ProductionQuality } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { Dialog } from "../../components/Dialog";
import { when, type Period } from "./model";

/** Parts shown in the table (the CSV has them all). */
const SHOWN_PARTS = 100;

const fixed = (value: number, digits = 3) => (Number.isFinite(value) ? value.toFixed(digits) : "—");

/** How a Cpk reads: 1.33 and up is capable, 1 to 1.33 is tight, below 1 makes rejects. */
export function cpkTone(cpk: number | null): "ok" | "warn" | "bad" | "" {
  if (cpk === null) return "";
  return cpk >= 1.33 ? "ok" : cpk >= 1 ? "warn" : "bad";
}

interface Props {
  quality: ProductionQuality;
  parts: ProductionPart[];
  period: Period;
}

export function Quality({ quality, parts, period }: Props) {
  const t = useT();
  const [onlyFailed, setOnlyFailed] = useState(false);
  const [picture, setPicture] = useState<{ part: ProductionPart; url: string } | null>(null);
  const checked = quality.passed + quality.failed;
  const shown = (onlyFailed ? parts.filter((p) => p.pass === false) : parts).slice(0, SHOWN_PARTS);
  const open = async (part: ProductionPart) => {
    if (!part.picture) return;
    try {
      setPicture({ part, url: await api.productionPicture(part.picture) });
    } catch (e) {
      ui.toastError(e);
    }
  };

  return (
    <>
      <div className="prod-tiles">
        <div className="prod-tile">
          <div className="prod-tile-label">{t("production.quality.parts")}</div>
          <div className="prod-tile-value">{quality.parts}</div>
          {quality.codes > 0 && <div className="prod-tile-note">{t("production.quality.codes", { n: quality.codes })}</div>}
        </div>
        <div className="prod-tile">
          <div className="prod-tile-label">{t("production.quality.passed")}</div>
          <div className="prod-tile-value">{checked ? `${((100 * quality.passed) / checked).toFixed(1)} %` : "—"}</div>
          {checked > 0 && <div className="prod-tile-note">{t("production.quality.ofChecked", { n: quality.passed, of: checked })}</div>}
        </div>
        <div className={`prod-tile${quality.failed > 0 ? " bad" : ""}`}>
          <div className="prod-tile-label">{t("production.quality.failed")}</div>
          <div className="prod-tile-value">{quality.failed}</div>
        </div>
      </div>

      {quality.reasons.length > 0 && (
        <div className="prod-scroll">
          <table className="prod-table">
            <thead>
              <tr>
                <th>{t("production.quality.reason")}</th>
                <th>{t("production.quality.where")}</th>
                <th className="num">{t("production.quality.count")}</th>
              </tr>
            </thead>
            <tbody>
              {quality.reasons.map((r) => (
                <tr key={`${r.job}\u001f${r.label}\u001f${r.check}`}>
                  <td>{r.check}</td>
                  <td className="muted">
                    {r.job} · {r.label}
                  </td>
                  <td className="num">{r.count}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {quality.stats.length > 0 && (
        <div className="prod-scroll">
          <table className="prod-table">
            <thead>
              <tr>
                <th>{t("production.quality.measure")}</th>
                <th className="num">{t("production.quality.n")}</th>
                <th className="num">{t("production.quality.mean")}</th>
                <th className="num">{t("production.quality.spread")}</th>
                <th className="num">{t("production.quality.limits")}</th>
                <th className="num" title={t("production.quality.cpk.hint")}>
                  Cpk
                </th>
                <th>{t("production.quality.trend")}</th>
              </tr>
            </thead>
            <tbody>
              {quality.stats.map((s) => (
                <tr key={`${s.job}\u001f${s.label}\u001f${s.check}`}>
                  <td>
                    <div>{s.check}</div>
                    <div className="prod-message">
                      {s.job} · {s.label}
                    </div>
                  </td>
                  <td className="num">{s.count}</td>
                  <td className="num mono">{fixed(s.mean)}</td>
                  <td className="num mono">{fixed(s.spread)}</td>
                  <td className="num mono">
                    {s.low === null ? "—" : fixed(s.low)} … {s.high === null ? "—" : fixed(s.high)}
                  </td>
                  <td className="num">
                    <span className={`prod-end ${cpkTone(s.cpk)}`}>{s.cpk === null ? "—" : s.cpk.toFixed(2)}</span>
                  </td>
                  <td>
                    <Trend stat={s} />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {parts.length > 0 && (
        <>
          <label className="row small prod-filter">
            <input type="checkbox" checked={onlyFailed} onChange={(e) => setOnlyFailed(e.target.checked)} />
            {t("production.quality.onlyFailed")}
          </label>
          <PartsTable parts={shown} period={period} onPicture={(p) => void open(p)} />
          {parts.length > SHOWN_PARTS && <p className="prod-hint">{t("production.quality.more", { n: SHOWN_PARTS })}</p>}
        </>
      )}

      <Dialog open={picture !== null} title={picture ? `${picture.part.job} · ${(picture.part.failed ?? []).join(", ")}` : ""} width={720} onClose={() => setPicture(null)}>
        {picture && <img className="prod-picture" src={picture.url} alt={t("production.quality.picture")} />}
      </Dialog>
    </>
  );
}

function PartsTable({ parts, period, onPicture }: { parts: ProductionPart[]; period: Period; onPicture: (part: ProductionPart) => void }) {
  const t = useT();
  return (
    <div className="prod-scroll">
      <table className="prod-table">
        <thead>
          <tr>
            <th>{t("production.col.time")}</th>
            <th>{t("production.quality.kind")}</th>
            <th>{t("production.quality.result")}</th>
            <th>{t("production.quality.text")}</th>
            <th aria-label={t("production.quality.picture")} />
          </tr>
        </thead>
        <tbody>
          {parts.map((p, i) => (
            <tr key={`${p.at}-${i}`}>
              <td className="mono">{when(p.at, period)}</td>
              <td className="prod-part">
                <div>{p.label}</div>
                <div className="prod-message">{p.job}</div>
              </td>
              <td>
                {p.pass === null ? (
                  <span className="muted">—</span>
                ) : (
                  <span className={`prod-end ${p.pass ? "ok" : "bad"}`}>{t(p.pass ? "production.quality.pass" : "production.quality.fail")}</span>
                )}
                {p.failed?.length ? <div className="prod-message">{p.failed.join(", ")}</div> : null}
              </td>
              <td className="mono selectable">
                {p.text ?? ""}
                {p.code ? <div className="prod-message">{p.code}</div> : null}
              </td>
              <td>
                {p.picture ? (
                  <button type="button" className="btn icon ghost sm" title={t("production.quality.picture")} aria-label={t("production.quality.picture")} onClick={() => onPicture(p)}>
                    <IconPhoto size={15} aria-hidden />
                  </button>
                ) : null}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** The latest values of a measurement against its limits. */
function Trend({ stat }: { stat: MeasureStat }) {
  const values = stat.recent;
  if (values.length < 2) return null;
  const [w, h] = [140, 32];
  const all = [...values, ...(stat.low === null ? [] : [stat.low]), ...(stat.high === null ? [] : [stat.high])];
  let [lo, hi] = [Math.min(...all), Math.max(...all)];
  if (hi - lo < 1e-9) [lo, hi] = [lo - 1, hi + 1];
  const y = (v: number) => h - 2 - ((v - lo) / (hi - lo)) * (h - 4);
  const x = (i: number) => (i / (values.length - 1)) * w;
  const line = values.map((v, i) => `${x(i).toFixed(1)},${y(v).toFixed(1)}`).join(" ");
  const out = (v: number) => (stat.low !== null && v < stat.low) || (stat.high !== null && v > stat.high);
  return (
    <svg className="prod-trend" width={w} height={h} viewBox={`0 0 ${w} ${h}`} aria-hidden>
      {stat.low !== null && <line className="limit" x1={0} x2={w} y1={y(stat.low)} y2={y(stat.low)} />}
      {stat.high !== null && <line className="limit" x1={0} x2={w} y1={y(stat.high)} y2={y(stat.high)} />}
      <polyline points={line} />
      {values.map((v, i) => (out(v) ? <circle key={i} cx={x(i)} cy={y(v)} r={2} /> : null))}
    </svg>
  );
}

/** Find parts by their code's text over the whole journal. */
export function FindCode({ period }: { period: Period }) {
  const t = useT();
  const [text, setText] = useState("");
  const [found, setFound] = useState<ProductionPart[] | null>(null);
  const search = async () => {
    try {
      setFound(await api.productionFindParts(text));
    } catch (e) {
      ui.toastError(e);
    }
  };
  return (
    <div className="prod-find">
      <form
        className="row"
        onSubmit={(e) => {
          e.preventDefault();
          void search();
        }}
      >
        <input
          className="input grow"
          value={text}
          placeholder={t("production.find.placeholder")}
          aria-label={t("production.find.placeholder")}
          spellCheck={false}
          onChange={(e) => setText(e.target.value)}
        />
        <button type="submit" className="btn sm" disabled={!text.trim()}>
          <IconSearch size={14} aria-hidden /> {t("production.find")}
        </button>
      </form>
      {found !== null &&
        (found.length === 0 ? (
          <p className="muted">{t("production.find.none")}</p>
        ) : (
          <>
            <p className="prod-hint">{t("production.find.count", { n: found.length })}</p>
            <PartsTable parts={found} period={{ ...period, from: 0 }} onPicture={() => undefined} />
          </>
        ))}
    </div>
  );
}
