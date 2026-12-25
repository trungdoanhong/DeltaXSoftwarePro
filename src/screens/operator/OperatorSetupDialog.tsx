import { taskReporter } from "../../workspace/tasks";
import { parseNumber } from "../../components/format";
import { ErrorNote } from "../../components/ErrorNote";
// The engineer's side of the operator screen: what it shows, which products it offers, which
// values the operator may change (within limits), the camera and start-up.
// Saved with the project by the core, which checks everything again. OWNER: ui-operator.
import { useEffect, useMemo, useState } from "react";
import { create } from "zustand";
import { IconArrowDown, IconArrowUp, IconPlus, IconTrash } from "@tabler/icons-react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, OperatorProduct, OperatorSetup, OperatorValue, ProgramMeta, VisionJob } from "../../api/types";
import { access } from "../../features/access/accessStore";
import { Dialog } from "../../components/Dialog";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { programName } from "../../api/programState";
import "./operator.css";

/** Global, so the top bar and the palette can open it. */
const useSetupUi = create<{ open: boolean }>(() => ({ open: false }));

export const operatorSetupUi = {
  open: () => useSetupUi.setState({ open: true }),
  close: () => useSetupUi.setState({ open: false }),
};

/** A row the operator may change, with the numbers as typed (checked on save). */
interface InputDraft {
  var: string;
  label: string;
  unit: string;
  min: string;
  max: string;
  step: string;
}

interface Draft {
  title: string;
  products: OperatorProduct[];
  /** The setup it started from: a save over a newer one is refused. */
  revision?: number;
  values: OperatorValue[];
  inputs: InputDraft[];
  camera: string | null;
  openAtStart: boolean;
}

const NO_JOBS: VisionJob[] = [];
const EMPTY: OperatorSetup = {
  title: "",
  products: [],
  product: null,
  values: [],
  inputs: [],
  camera: null,
  openAtStart: false,
  hasPin: false,
};

/** Every role any product names, in the order they first appear. */
function rolesOf(products: readonly OperatorProduct[]): string[] {
  const roles: string[] = [];
  for (const p of products) for (const j of p.jobs ?? []) if (!roles.some((r) => r.toLowerCase() === j.role.toLowerCase())) roles.push(j.role);
  return roles;
}

function toDraft(setup: OperatorSetup): Draft {
  // Each product's jobs follow the roles by place, so a role is edited once for all.
  const roles = rolesOf(setup.products);
  return {
    title: setup.title,
    products: setup.products.map((p) => ({
      ...p,
      code: p.code ?? "",
      programs: [...p.programs],
      jobs: roles.map((role) => ({ role, job: (p.jobs ?? []).find((j) => j.role.toLowerCase() === role.toLowerCase())?.job ?? "" })),
    })),
    revision: setup.revision,
    values: setup.values.map((v) => ({ ...v })),
    inputs: setup.inputs.map((i) => ({
      var: i.var,
      label: i.label,
      unit: i.unit,
      min: String(i.min),
      max: String(i.max),
      step: i.step === null ? "" : String(i.step),
    })),
    camera: setup.camera,
    openAtStart: setup.openAtStart,
  };
}

const num = (text: string) => parseNumber(text) ?? Number.NaN;

/** The draft as the core takes it; a message when a number cannot be read. */
function fromDraft(draft: Draft, hasPin: boolean): { setup: OperatorSetup } | { error: string } {
  const inputs = [];
  for (const row of draft.inputs) {
    const min = num(row.min);
    const max = num(row.max);
    const step = row.step.trim() === "" ? null : num(row.step);
    if (row.min.trim() === "" || row.max.trim() === "" || !Number.isFinite(min) || !Number.isFinite(max) || (step !== null && !Number.isFinite(step))) {
      return { error: row.var || "?" };
    }
    inputs.push({ var: row.var.trim(), label: row.label.trim(), unit: row.unit.trim(), min, max, step });
  }
  return {
    setup: {
      title: draft.title.trim(),
      products: draft.products.map((p) => ({ ...p, name: p.name.trim(), code: p.code.trim(), jobs: p.jobs.map((j) => ({ ...j, role: j.role.trim() })) })),
      // Chosen on the operator screen, by a PLC or a program: never by this dialog.
      product: null,
      revision: draft.revision,
      values: draft.values.map((v) => ({ var: v.var.trim(), label: v.label.trim(), unit: v.unit.trim() })),
      inputs,
      camera: draft.camera,
      openAtStart: draft.openAtStart,
      hasPin,
    },
  };
}

export function OperatorSetupDialog() {
  const open = useSetupUi((s) => s.open);
  const t = useT();
  const stored = useApp((s) => s.operator);
  const project = useApp((s) => s.project);
  const programs = useApp((s) => s.programs);
  const vars = useApp((s) => s.vars);
  const [draft, setDraft] = useState<Draft>(() => toDraft(EMPTY));
  const jobs = useApp((s) => s.vision?.jobs) ?? NO_JOBS;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | ApiError | null>(null);

  useEffect(() => {
    if (!open) return;
    setDraft(toDraft(stored ?? EMPTY));
    setError(null);
    // Only when the dialog opens: later changes of the stored setup are this dialog's own.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const programList = useMemo(
    () => Object.values(programs).sort((a, b) => programName(a).localeCompare(programName(b))),
    [programs],
  );
  const varNames = useMemo(() => Object.keys(vars).sort(), [vars]);
  const numberVars = useMemo(() => varNames.filter((n) => vars[n].value.type === "number"), [varNames, vars]);

  const patch = (next: Partial<Draft>) => setDraft((d) => ({ ...d, ...next }));

  const save = async (andOpen: boolean) => {
    const built = fromDraft(draft, stored?.hasPin ?? false);
    if ("error" in built) {
      setError(t("op.setup.badNumber", { name: built.error }));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const record = taskReporter();
      const saved = await api.setOperatorSetup(built.setup);
      useApp.setState({ operator: saved });
      if (saved.values.some(v => v.var === "Made") && saved.products.some(p => p.name.trim())) record("setup");
      ui.toast("success", t("op.setup.saved"));
      operatorSetupUi.close();
      if (andOpen) void access.enterOperator();
    } catch (e) {
      const refused = toApiError(e);
      if (refused.code === "busy") setError(t("op.setup.running"));
      else setError(refused);
    } finally {
      setBusy(false);
    }
  };

  /** Someone else saved the setup: start again from theirs. */
  const reload = async () => {
    try {
      const now = await api.operatorSetup();
      useApp.setState({ operator: now });
      setDraft(toDraft(now));
      setError(null);
    } catch (e) {
      setError(toApiError(e));
    }
  };

  return (
    <Dialog
      open={open}
      title={t("op.setup.title")}
      onClose={operatorSetupUi.close}
      busy={busy}
      strict
      width={720}
      footer={
        <>
          {typeof error === "string" ? (
            <span className="ws-field-error ops-foot-error" role="alert">
              {error}
            </span>
          ) : error?.code === "conflict" ? (
            <span className="ws-field-error ops-foot-error" role="alert">
              {t("op.setup.conflict")}{" "}
              <button type="button" className="btn sm" onClick={() => void reload()}>
                {t("op.setup.reload")}
              </button>
            </span>
          ) : error ? (
            <ErrorNote error={error} />
          ) : null}
          <button type="button" className="btn" onClick={operatorSetupUi.close} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn" onClick={() => void save(false)} disabled={busy}>
            {t("op.setup.save")}
          </button>
          <button type="button" className="btn primary" onClick={() => void save(true)} disabled={busy}>
            {t("op.setup.saveOpen")}
          </button>
        </>
      }
    >
      <div className="ops">
        <p className="muted">{t("op.setup.intro")}</p>

        <label className="ops-field">
          <span className="ops-label">{t("op.setup.heading")}</span>
          <input
            className="ops-text"
            value={draft.title}
            maxLength={100}
            placeholder={project?.name ?? t("op.setup.headingHint")}
            onChange={(e) => patch({ title: e.target.value })}
          />
        </label>

        <Products draft={draft} programs={programList} jobs={jobs} onChange={(products) => patch({ products })} />

        <section className="ops-section">
          <h3 className="ops-heading">{t("op.setup.values")}</h3>
          <p className="ops-hint">{t("op.setup.valuesHint")}</p>
          {draft.values.map((row, n) => (
            <div key={n} className="ops-row ops-row-values">
              <VarField
                value={row.var}
                names={varNames}
                listId="ops-vars"
                onChange={(v) => patch({ values: draft.values.map((r, i) => (i === n ? { ...r, var: v } : r)) })}
              />
              <input
                className="ops-text"
                placeholder={t("op.setup.label")}
                aria-label={t("op.setup.label")}
                value={row.label}
                onChange={(e) => patch({ values: draft.values.map((r, i) => (i === n ? { ...r, label: e.target.value } : r)) })}
              />
              <input
                className="ops-text ops-unit"
                placeholder={t("op.setup.unit")}
                aria-label={t("op.setup.unit")}
                value={row.unit}
                onChange={(e) => patch({ values: draft.values.map((r, i) => (i === n ? { ...r, unit: e.target.value } : r)) })}
              />
              <RemoveButton onClick={() => patch({ values: draft.values.filter((_, i) => i !== n) })} />
            </div>
          ))}
          <AddButton onClick={() => patch({ values: [...draft.values, { var: "", label: "", unit: "" }] })} />
        </section>

        <section className="ops-section">
          <h3 className="ops-heading">{t("op.setup.inputs")}</h3>
          <p className="ops-hint">{t("op.setup.inputsHint")}</p>
          {draft.inputs.length > 0 && (
            <div className="ops-row ops-row-inputs ops-row-head" aria-hidden>
              <span>{t("op.setup.var")}</span>
              <span>{t("op.setup.label")}</span>
              <span>{t("op.setup.unit")}</span>
              <span>{t("op.setup.min")}</span>
              <span>{t("op.setup.max")}</span>
              <span>{t("op.setup.step")}</span>
              <span />
            </div>
          )}
          {draft.inputs.map((row, n) => {
            const set = (next: Partial<InputDraft>) =>
              patch({ inputs: draft.inputs.map((r, i) => (i === n ? { ...r, ...next } : r)) });
            return (
              <div key={n} className="ops-row ops-row-inputs">
                <VarField value={row.var} names={numberVars} listId="ops-number-vars" onChange={(v) => set({ var: v })} />
                <input className="ops-text" aria-label={t("op.setup.label")} value={row.label} onChange={(e) => set({ label: e.target.value })} />
                <input className="ops-text" aria-label={t("op.setup.unit")} value={row.unit} onChange={(e) => set({ unit: e.target.value })} />
                <input className="ops-text ops-num" inputMode="decimal" aria-label={t("op.setup.min")} value={row.min} onChange={(e) => set({ min: e.target.value })} />
                <input className="ops-text ops-num" inputMode="decimal" aria-label={t("op.setup.max")} value={row.max} onChange={(e) => set({ max: e.target.value })} />
                <input className="ops-text ops-num" inputMode="decimal" aria-label={t("op.setup.step")} value={row.step} onChange={(e) => set({ step: e.target.value })} />
                <RemoveButton onClick={() => patch({ inputs: draft.inputs.filter((_, i) => i !== n) })} />
              </div>
            );
          })}
          <AddButton
            onClick={() => patch({ inputs: [...draft.inputs, { var: "", label: "", unit: "", min: "0", max: "100", step: "" }] })}
          />
        </section>

        <label className="ops-field">
          <span className="ops-label">{t("op.setup.camera")}</span>
          <select className="ops-text" value={draft.camera ?? ""} onChange={(e) => patch({ camera: e.target.value || null })}>
            <option value="">{t("op.setup.cameraNone")}</option>
            {jobs.map((job) => (
              <option key={job.id} value={job.id}>
                {job.name || job.id}
              </option>
            ))}
            {draft.camera && !jobs.some((j) => j.id === draft.camera) && <option value={draft.camera}>{draft.camera}</option>}
          </select>
        </label>

        <label className="ws-check">
          <input type="checkbox" checked={draft.openAtStart} onChange={(e) => patch({ openAtStart: e.target.checked })} />
          <span>{t("op.setup.startup")}</span>
        </label>

        <PinSection hasPin={stored?.hasPin ?? false} />

        <datalist id="ops-vars">
          {varNames.map((n) => (
            <option key={n} value={n} />
          ))}
        </datalist>
        <datalist id="ops-number-vars">
          {numberVars.map((n) => (
            <option key={n} value={n} />
          ))}
        </datalist>
      </div>
    </Dialog>
  );
}

function Products({
  draft,
  programs,
  jobs,
  onChange,
}: {
  draft: Draft;
  programs: ProgramMeta[];
  jobs: VisionJob[];
  onChange(products: OperatorProduct[]): void;
}) {
  const t = useT();
  const set = (n: number, next: Partial<OperatorProduct>) => onChange(draft.products.map((p, i) => (i === n ? { ...p, ...next } : p)));
  const byId = new Map(programs.map((p) => [p.id, p]));
  // Roles are kept by place in every product's jobs (see toDraft).
  const roles = draft.products[0]?.jobs.map((j) => j.role) ?? [];
  const eachJobs = (change: (jobs: OperatorProduct["jobs"]) => OperatorProduct["jobs"]) =>
    onChange(draft.products.map((p) => ({ ...p, jobs: change(p.jobs) })));

  return (
    <section className="ops-section">
      <h3 className="ops-heading">{t("op.setup.products")}</h3>
      <p className="ops-hint">{t("op.setup.productsHint")}</p>
      {draft.products.map((product, n) => {
        const chosen = product.programs;
        const others = programs.filter((p) => !chosen.includes(p.id));
        const move = (from: number, to: number) => {
          const list = [...chosen];
          const [id] = list.splice(from, 1);
          list.splice(to, 0, id);
          set(n, { programs: list });
        };
        return (
          <div key={product.id || `new-${n}`} className="ops-product">
            <div className="ops-row ops-row-product">
              <input
                className="ops-text"
                placeholder={t("op.setup.product.name")}
                aria-label={t("op.setup.product.name")}
                value={product.name}
                maxLength={60}
                onChange={(e) => set(n, { name: e.target.value })}
              />
              <input
                className="ops-text"
                placeholder={t("op.setup.product.code")}
                aria-label={t("op.setup.product.code")}
                title={t("op.setup.product.codeHint")}
                value={product.code}
                maxLength={60}
                spellCheck={false}
                onChange={(e) => set(n, { code: e.target.value })}
              />
              <RemoveButton label={t("op.setup.product.remove")} onClick={() => onChange(draft.products.filter((_, i) => i !== n))} />
            </div>
            <div className="ops-label">{t("op.setup.product.programs")}</div>
            {programs.length === 0 && <p className="ops-hint">{t("op.setup.product.noPrograms")}</p>}
            <ol className="ops-programs">
              {chosen.map((id, i) => (
                <li key={id} className="ops-program is-on">
                  <label className="ws-check">
                    <input type="checkbox" checked onChange={() => set(n, { programs: chosen.filter((p) => p !== id) })} />
                    <span>
                      <span className="ops-order">{i + 1}.</span> {byId.get(id) ? programName(byId.get(id)!) : id}
                    </span>
                  </label>
                  <span className="ops-program-moves">
                    <button type="button" className="ws-icon-btn sm" disabled={i === 0} onClick={() => move(i, i - 1)} aria-label="↑">
                      <IconArrowUp size={14} />
                    </button>
                    <button type="button" className="ws-icon-btn sm" disabled={i === chosen.length - 1} onClick={() => move(i, i + 1)} aria-label="↓">
                      <IconArrowDown size={14} />
                    </button>
                  </span>
                </li>
              ))}
              {others.map((p) => (
                <li key={p.id} className="ops-program">
                  <label className="ws-check">
                    <input type="checkbox" checked={false} onChange={() => set(n, { programs: [...chosen, p.id] })} />
                    <span>{programName(p)}</span>
                  </label>
                </li>
              ))}
            </ol>
            {roles.length > 0 && (
              <>
                <div className="ops-label">{t("op.setup.product.jobs")}</div>
                {product.jobs.map((job, r) => (
                  <label key={r} className="ops-row ops-row-job">
                    <span className="ops-role">{job.role || t("op.setup.role.unnamed")}</span>
                    <select
                      className="ops-text"
                      value={job.job}
                      onChange={(e) => set(n, { jobs: product.jobs.map((j, i) => (i === r ? { ...j, job: e.target.value } : j)) })}
                    >
                      <option value="">{t("op.setup.role.pick")}</option>
                      {jobs.map((v) => (
                        <option key={v.id} value={v.id}>
                          {v.name || v.id}
                        </option>
                      ))}
                      {job.job && !jobs.some((v) => v.id === job.job) && <option value={job.job}>{job.job}</option>}
                    </select>
                  </label>
                ))}
              </>
            )}
          </div>
        );
      })}
      <AddButton
        label={t("op.setup.product.add")}
        disabled={draft.products.length >= 20}
        onClick={() => onChange([...draft.products, { id: "", name: "", programs: [], code: "", jobs: roles.map((role) => ({ role, job: "" })) }])}
      />
      {draft.products.length > 0 && (
        <>
          <h4 className="ops-subheading">{t("op.setup.roles")}</h4>
          <p className="ops-hint">{t("op.setup.rolesHint")}</p>
          {roles.map((role, r) => (
            <div key={r} className="ops-row ops-row-role">
              <input
                className="ops-text"
                placeholder={t("op.setup.role.name")}
                aria-label={t("op.setup.role.name")}
                value={role}
                maxLength={60}
                onChange={(e) => eachJobs((list) => list.map((j, i) => (i === r ? { ...j, role: e.target.value } : j)))}
              />
              <RemoveButton label={t("op.setup.role.remove")} onClick={() => eachJobs((list) => list.filter((_, i) => i !== r))} />
            </div>
          ))}
          <AddButton
            label={t("op.setup.role.add")}
            disabled={roles.length >= 8}
            onClick={() => eachJobs((list) => [...list, { role: "", job: "" }])}
          />
        </>
      )}
    </section>
  );
}

/** Leaving the screen is behind the engineer password now; an old PIN can only be removed. */
function PinSection({ hasPin }: { hasPin: boolean }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<ApiError | null>(null);

  const removePin = async () => {
    setBusy(true);
    setError(null);
    try {
      useApp.setState({ operator: await api.setOperatorPin(null) });
      ui.toast("success", t("access.pin.removed"));
    } catch (e) {
      setError(toApiError(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="ops-section">
      <h3 className="ops-heading">{t("access.pin.title")}</h3>
      <p className="ops-hint">{t("access.pin.now")}</p>
      <div className="ops-row ops-row-pin">
        <button
          type="button"
          className="btn"
          onClick={() => {
            operatorSetupUi.close();
            ui.openSettings("access");
          }}
        >
          {t("access.pin.open")}
        </button>
      </div>
      {hasPin && (
        <>
          <p className="ops-hint">{t("access.pin.old")}</p>
          <div className="ops-row ops-row-pin">
            <button type="button" className="btn" disabled={busy} onClick={() => void removePin()}>
              {t("access.pin.remove")}
            </button>
          </div>
        </>
      )}
      {error && <ErrorNote error={error} />}
    </section>
  );
}

function VarField({ value, names, listId, onChange }: { value: string; names: string[]; listId: string; onChange(v: string): void }) {
  const t = useT();
  return (
    <input
      className="ops-text ops-var"
      list={names.length > 0 ? listId : undefined}
      placeholder={t("op.setup.var")}
      aria-label={t("op.setup.var")}
      value={value}
      spellCheck={false}
      onChange={(e) => onChange(e.target.value)}
    />
  );
}

function AddButton({ onClick, label, disabled }: { onClick(): void; label?: string; disabled?: boolean }) {
  const t = useT();
  return (
    <button type="button" className="btn ghost ops-add" onClick={onClick} disabled={disabled}>
      <IconPlus size={15} aria-hidden />
      {label ?? t("op.setup.add")}
    </button>
  );
}

function RemoveButton({ onClick, label }: { onClick(): void; label?: string }) {
  const t = useT();
  const text = label ?? t("op.setup.remove");
  return (
    <button type="button" className="ws-icon-btn" onClick={onClick} aria-label={text} title={text}>
      <IconTrash size={15} />
    </button>
  );
}
