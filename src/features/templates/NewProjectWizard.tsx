// "New project": a name, what the cell will do, a few questions, and then the cell is made
// — a simulated robot, the Vision job, the taught points, the program and the operator
// screen — so a newcomer runs something before writing a line.
// OWNER: ui-templates.
import "./templates.css";
import { programsHoldCell } from "../../api/motionReadiness";
import type { ApiError } from "../../api/types";
import { ErrorNote } from "../../components/ErrorNote";
import { errorText } from "../../components/format";
import { DeviceIcon } from "../../components/DeviceIcon";
import { IconArrowsRightLeft, IconCamera, IconCheck, IconFile, IconGridDots, IconPackage, IconRotateClockwise } from "@tabler/icons-react";
import { useEffect, useMemo, useState, type ReactNode } from "react";
import { api } from "../../api";
import { hasCode, toApiError } from "../../api/errors";
import { NumberField } from "../../components/NumberField";
import { Spinner } from "../../components/Spinner";
import { useT } from "../../i18n";
import { flushLayoutSave } from "../../screens/workbench/layoutStore";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { access } from "../access/accessStore";
import { projectNameProblem } from "../project/names";
import { Dialog } from "../../components/Dialog";
import { Switch } from "../../components/Switch";
import { fillProject, type CellMade } from "./apply";
import { FEEDER_PROFILE, answersProblem, CELL_TEMPLATES, DEFAULT_ANSWERS, MAX_KINDS, MAX_TRAY_SIDE, MIN_KINDS, practiceOf, type TemplateAnswers, type TemplateId } from "./plan";
import { defaultTray, type FeederTray } from "./feeder";
import { createElbotLab, resumeElbot } from "../academy/elbot/session";
import { resumeGuide } from "../academy/progress";
import { projectKey } from "../../workspace/tasks";
import { TrayFields } from "./FeederTray";
import { CartonMode, CartonSize } from "./CartonMode";
import { CLEARANCE, cartonDefaults } from "./carton";
import { PackingFields } from "./PackingFields";
import { packingRig, standardPack } from "./packing";
import { GUIDE_STEP, openCellGuide } from "./guideStore";
import { ModelSelect } from "../../components/ModelSelect";

type Step = "what" | "ask" | "working" | "done";

const ICONS: Record<TemplateId, ReactNode> = {
  feeder: <IconRotateClockwise size={20} aria-hidden />,
  empty: <IconFile size={20} aria-hidden />,
  pickPlace: <IconArrowsRightLeft size={20} aria-hidden />,
  sort: <IconCamera size={20} aria-hidden />,
  belt: <DeviceIcon kind="conveyor" size={20} />,
  tray: <IconGridDots size={20} aria-hidden />,
  pack: <IconPackage size={20} aria-hidden />,
};

const TEMPLATES: TemplateId[] = ["empty", ...CELL_TEMPLATES];

export function NewProjectWizard({ onClose, initial = "empty", guided = false, tray, launch, packing, elbot }: {
  elbot?: boolean;
  packing?: TemplateAnswers["packing"];
  launch?: { id: number; mode: "guided" | "solo" | "exam" };
  onClose(): void; initial?: TemplateId; guided?: boolean; tray?: FeederTray;
}) {
  const t = useT();
  const projectsDir = useApp((s) => s.appInfo?.projectsDir ?? "");
  const profiles = useApp((s) => s.profiles);
  const robots = useMemo(() => profiles.filter((p) => p.kind === "robot"), [profiles]);

  const [step, setStep] = useState<Step>("what");
  const exam = guided && launch?.mode === "exam";
  const [name, setName] = useState(elbot ? "Elbot Academy" : packing ? "D600 Packing" : exam ? "D600 Exam" : guided ? "D600 Academy" : "");
  const [template, setTemplate] = useState<TemplateId>(initial);
  const [model, setModel] = useState(() => (robots.find((p) => p.simulated) ?? robots[0])?.id ?? "");
  const [wantSim, setWantSim] = useState(true);
  const [answers, setAnswers] = useState<TemplateAnswers>({ ...DEFAULT_ANSWERS, packing, feeder: tray ?? defaultTray });
  const [nameError, setNameError] = useState<string | null>(null);
  const [made, setMade] = useState<CellMade | null>(null);
  const [failure, setFailure] = useState<ApiError | null>(null);

  const feeder = template === "feeder";
  const profile = robots.find((p) => p.id === (elbot ? "elbot" : feeder || packing ? FEEDER_PROFILE : model)) ?? null;
  const simulate = (feeder || !!packing || wantSim) && profile?.simulated === true;
  const canPack = template === "pack" && !!profile && !!packingRig(profile.id);
  // A previous selection must not follow a change of model, template or link.
  const configured = {
    ...answers,
    indexing: template === "pack" && !guided ? answers.indexing : undefined,
    packing: canPack && simulate ? answers.packing : undefined,
    logoReference: canPack && !simulate ? answers.logoReference : undefined,
    pouchAngle: canPack && !guided ? answers.pouchAngle : undefined,
    carton: template === "pack" && !guided ? { ...(answers.carton ?? cartonDefaults(simulate)), ...(answers.indexing ? {} : { layers: 1 }) } : undefined,
  };
  const turn = configured.pouchAngle !== undefined ? "edges" : configured.packing || configured.logoReference !== undefined ? "logo" : "none";
  /** Answers that belong to one model, template or link. */
  const forget = { packing: undefined, logoReference: undefined, pouchAngle: undefined, indexing: undefined, carton: undefined };
  const nameProblem = projectNameProblem(name);
  const problem = answersProblem(template, configured, profile?.workspace ?? null, profile?.geometry);
  const practice = practiceOf(template);

  useEffect(() => setNameError(null), [name]);

  const finish = (operator: boolean) => {
    onClose();
    if (operator) void access.enterOperator();
    else ui.showWorkbench();
  };

  const create = async () => {
    if (nameProblem || problem) return;
    if (guided && (!profile || !simulate || !(elbot || feeder || configured.packing))) return;
    const current = useApp.getState();
    if ((guided || configured.packing || configured.indexing) && (programsHoldCell(current.cell) ||
      Object.values(current.devices).some(d => d.config.link.type !== "simulated" && d.connection !== "disconnected"))) {
      setNameError(t("ac.blocked"));
      return;
    }
    flushLayoutSave(); // the open project's layout goes out before the switch
    const cell = template === "empty" ? null : template;
    setStep("working");
    let created;
    try {
      created = await api.newProject(name.trim());
    } catch (e) {
      // Shown next to the field: the user fixes the name and tries again.
      setNameError(hasCode(e, "conflict") ? t("project.name.taken") : errorText(toApiError(e), t));
      setStep("what");
      return;
    }
    if (elbot && guided && launch) {
      try {
        const session = projectKey(created);
        const sim = await createElbotLab(session, launch.id);
        onClose();
        if (!sim) return;
        resumeElbot(session, launch.id, launch.mode === "solo" ? "solo" : "guided");
        ui.showWorkbench(sim.config.id);
      } catch (e) {
        setFailure(toApiError(e));
        setStep("done");
      }
      return;
    }
    if (!cell || !profile) {
      ui.toast("success", t("project.created", { name: created.name }));
      finish(false);
      return;
    }
    try {
      const result = await fillProject({ template: cell, profile, simulate, answers: configured, exam }, t);
      setMade(result);
      if (guided && result.robot) {
        const setup = await api.operatorSetup();
        if ((await api.projectInfo()).path !== created.path) return onClose();
        useApp.setState({ operator: setup });
        onClose();
        resumeGuide(projectKey(created), launch?.id, launch?.mode === "solo" ? "solo" : "guided");
        ui.showWorkbench(result.robot.config.id);
        return;
      }
    } catch (e) {
      setFailure(toApiError(e));
    }
    // No event tells of a changed operator screen: whoever changes it puts it in the store.
    useApp.setState({ operator: await api.operatorSetup().catch(() => useApp.getState().operator) });
    setStep("done");
  };

  const next = () => {
    if (nameProblem) return;
    if (guided || template === "empty") void create();
    else setStep("ask");
  };

  const set = (patch: Partial<TemplateAnswers>) => setAnswers((current) => ({ ...current, ...patch }));
  const working = step === "working";

  const footer =
    step === "what" ? (
      <>
        <button type="button" className="btn" onClick={onClose}>
          {t("common.cancel")}
        </button>
        <button type="button" className="btn primary" onClick={next} disabled={nameProblem !== null}>
          {t(elbot ? "armLab.create" : packing ? "pack.launch" : exam ? "learn.newExam" : guided ? "guide.create" : template === "empty" ? "project.new.create" : "templates.next")}
        </button>
      </>
    ) : step === "ask" ? (
      <>
        <button type="button" className="btn" onClick={() => setStep("what")}>
          {t("templates.back")}
        </button>
        <button type="button" className="btn primary" onClick={() => void create()} disabled={problem !== null || !profile}>
          {t("templates.create")}
        </button>
      </>
    ) : step === "done" ? (
      <>
        <button type="button" className="btn" onClick={() => finish(false)}>
          {t("templates.done.workbench.open")}
        </button>
        {/* The guide is written for this robot, with a PLC that runs the cartons' belt. */}
        {made?.plan.indexing && made.plan.indexing.drive !== "conveyor" && profile?.id === "delta-x-s-d800" && (
          <button
            type="button"
            className="btn"
            onClick={() => {
              finish(false);
              openCellGuide(made.robot ? GUIDE_STEP.signals : GUIDE_STEP.connect);
            }}
          >
            {t("templates.done.guide")}
          </button>
        )}
        {made && !made.robot && (
          // No device was added: the first thing to do is to connect the robot.
          <button
            type="button"
            className="btn primary"
            data-autofocus
            onClick={() => {
              finish(false);
              ui.openAddDevice();
            }}
          >
            {t("templates.done.connect")}
          </button>
        )}
        {made?.robot && (
          <button type="button" className="btn primary" data-autofocus onClick={() => finish(true)}>
            {t("templates.done.operator.open")}
          </button>
        )}
      </>
    ) : undefined;

  return (
    <Dialog
      open
      title={
        guided && step === "what" ? t("ac.title") : step === "done" && !failure
          ? t("templates.done.title")
          : template !== "empty" && (step === "what" || step === "ask")
            ? `${t("project.new.title")} · ${t("templates.step", { n: step === "what" ? 1 : 2 })}`
            : t("project.new.title")
      }
      // Once the project exists, closing the dialog shows it.
      onClose={step === "done" ? () => finish(false) : onClose}
      busy={working}
      strict={step !== "what"}
      width={560}
      className="tp-dialog"
      footer={footer}
    >
      {step === "what" && (
        <>
          <div className="field">
            <label htmlFor="tp-project-name">{t("project.name")}</label>
            <input
              id="tp-project-name"
              className="input"
              data-autofocus
              value={name}
              maxLength={120}
              autoComplete="off"
              spellCheck={false}
              placeholder={t("project.name.placeholder")}
              onChange={(e) => setName(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") next();
              }}
              aria-invalid={Boolean(nameError) || (name !== "" && nameProblem !== null)}
            />
            {name !== "" && nameProblem && <div className="ws-field-error">{t(nameProblem)}</div>}
            {nameError && <div className="ws-field-error">{nameError}</div>}
          </div>
          {guided ? <p className="tp-note">{t(elbot ? "armLab.intro" : packing ? "pack.intro" : exam ? "learn.examIntro" : "guide.intro")}</p> : <>
          <div className="tp-what" id="tp-what-label">
            {t("templates.what")}
          </div>
          <div className="tp-cards" role="radiogroup" aria-labelledby="tp-what-label">
            {TEMPLATES.map((id) => (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={template === id}
                className={`tp-card${template === id ? " is-chosen" : ""}`}
                onClick={() => {
                  if (id !== template) set(forget);
                  setTemplate(id);
                }}
                onDoubleClick={next}
              >
                <span className="tp-card-icon">{ICONS[id]}</span>
                <span className="tp-card-text">
                  <span className="tp-card-title">{t(`templates.${id}.title`)}</span>
                  <span className="tp-card-hint">{t(`templates.${id}.hint`)}</span>
                </span>
              </button>
            ))}
          </div>
          </>}
          <div className="ws-hint selectable">{t("project.new.hint", { dir: projectsDir })}</div>
        </>
      )}

      {step === "ask" && (
        <div className="tp-form">
          <div className="tp-chosen">
            <span className="tp-card-icon">{ICONS[template]}</span>
            <span className="tp-card-text">
              <span className="tp-card-title">{t(`templates.${template}.title`)}</span>
              <span className="tp-card-hint">{t(`templates.${template}.hint`)}</span>
            </span>
          </div>

          {feeder ? (
            <div className="field">
              <strong>{t("templates.feeder.only")}</strong>
              <div className="tp-note">{t("templates.feeder.explain")}</div>
              <TrayFields value={answers.feeder ?? defaultTray} change={feeder => set({ feeder })} />
            </div>
          ) : (
            <>
              <div className="field">
                <label htmlFor="tp-robot">{t("templates.robot")}</label>
                <ModelSelect id="tp-robot" profiles={robots} value={model} onChange={id => { setModel(id); set(forget); }} />
                <div className="tp-note">{t("templates.robot.hint")}</div>
              </div>

              <div className="tp-switch">
                <Switch label={t("templates.sim")} checked={simulate} disabled={!profile?.simulated} onChange={on => { setWantSim(on); set(forget); }} />
                <div>
                  <div className="tp-switch-label">{t("templates.sim")}</div>
                  <div className="tp-note">{t(!profile?.simulated ? "templates.sim.none" : simulate ? "templates.sim.on" : "templates.sim.off")}</div>
                </div>
              </div>
            </>
          )}
          {practice && !feeder && !configured.packing && (
            <div className="field">
              <span className="label">{t("templates.camera")}</span>
              <div className="tp-note">
                {simulate
                  ? t(practice === "belt" ? "templates.camera.practiceBelt" : "templates.camera.practice")
                  : t("templates.camera.later", { job: practice === "belt" ? "Belt" : "Parts" })}
              </div>
            </div>
          )}

          {template === "sort" && !simulate && (
            <div className="field">
              <label htmlFor="tp-kinds">{t("templates.kinds")}</label>
              <NumberField id="tp-kinds" label={t("templates.kinds")} value={answers.kinds} min={MIN_KINDS} max={MAX_KINDS} width="96px" onChange={(v) => set({ kinds: v ?? 0 })} />
              <div className="tp-note">{t("templates.kinds.hint")}</div>
            </div>
          )}

          {template === "tray" && (
            <>
              <div className="tp-row">
                <div className="field">
                  <label htmlFor="tp-rows">{t("templates.rows")}</label>
                  <NumberField id="tp-rows" label={t("templates.rows")} value={answers.rows} min={1} max={MAX_TRAY_SIDE} onChange={(v) => set({ rows: v ?? 0 })} />
                </div>
                <div className="field">
                  <label htmlFor="tp-columns">{t("templates.columns")}</label>
                  <NumberField id="tp-columns" label={t("templates.columns")} value={answers.columns} min={1} max={MAX_TRAY_SIDE} onChange={(v) => set({ columns: v ?? 0 })} />
                </div>
                <div className="field">
                  <label htmlFor="tp-pitch">{t("templates.pitch")}</label>
                  <NumberField id="tp-pitch" label={t("templates.pitch")} value={answers.pitch} min={5} max={200} unit="mm" onChange={(v) => set({ pitch: v ?? 0 })} />
                </div>
              </div>
              {!problem && <div className="tp-note">{t("templates.tray.places", { n: answers.rows * answers.columns })}</div>}
            </>
          )}

          {template === "pickPlace" && <div className="tp-note">{t("templates.nothingToAsk")}</div>}

          {template === "pack" && (
            <div className="field">
              {canPack && <>
                <label htmlFor="tp-turn">{t("templates.pack.turn")}</label>
                <select id="tp-turn" className="input" value={turn} onChange={e => {
                  const next = e.target.value;
                  set({
                    packing: next !== "none" && simulate ? configured.packing ?? standardPack : undefined,
                    logoReference: next === "logo" && !simulate ? 0 : undefined,
                    pouchAngle: next === "edges" ? 0 : undefined,
                  });
                }}>
                  <option value="none">{t("templates.pack.turn.none")}</option>
                  <option value="edges">{t("templates.pack.turn.edges")}</option>
                  <option value="logo">{t("templates.pack.align")}</option>
                </select>
                <div className="tp-note">{t(turn === "none" ? "templates.pack.turn.noneHint" : turn === "edges" ? "templates.pack.turn.edgesHint"
                  : simulate ? "templates.pack.marked" : "templates.pack.axes")}</div>
                {turn === "edges" && <div className="tp-note">{t("templates.pack.axes")}</div>}
                {configured.pouchAngle !== undefined && <>
                  <label htmlFor="tp-angle">{t("templates.pack.angle")}</label>
                  <NumberField id="tp-angle" label={t("templates.pack.angle")} unit="°" width="110px"
                    value={configured.pouchAngle} min={-90} max={90} onChange={pouchAngle => set({ pouchAngle })}/>
                  <div className="tp-note">{t("templates.pack.angleHint")}</div>
                </>}
                {configured.logoReference !== undefined && <>
                  <label htmlFor="tp-logo">{t("templates.pack.reference")}</label>
                  <NumberField id="tp-logo" label={t("templates.pack.reference")} unit="°" width="110px"
                    value={configured.logoReference} min={-180} max={180} onChange={logoReference => set({ logoReference })}/>
                  <div className="tp-note">{t("templates.pack.referenceHint")}</div>
                </>}
                {configured.packing && <>
                  <PackingFields value={configured.packing} change={packing => set({ packing })}/>
                  <span className="tp-note">{t("pack.unit")}</span>
                </>}
              </>}
              <CartonMode value={configured.indexing} simulate={simulate} packing={configured.packing}
                change={indexing => set({ indexing })}/>
              {configured.carton && <CartonSize value={configured.carton} indexed={!!configured.indexing} change={carton => set({ carton })}/>}
            </div>
          )}

          {(configured.packing || configured.indexing) && nameError && <div className="ws-field-error" role="alert">{nameError}</div>}
          {problem === "templates.carton.need" ? <div className="tp-note" role="status">{t(problem)}</div> : problem && (
            <div className="ws-field-error" role="alert">
              {t(problem)}
            </div>
          )}
        </div>
      )}

      {working && (
        <div className="tp-working" role="status" aria-busy="true">
          <Spinner size={18} />
          <span>{t("templates.working")}</span>
        </div>
      )}

      {step === "done" && (
        <div className="tp-done">
          {failure && (
            <div className="tp-failed" role="alert">
              <p>{t("templates.failed")}</p>
              <ErrorNote error={failure} />
            </div>
          )}
          {made && <Summary made={made} model={profile?.name ?? model} template={template} />}
        </div>
      )}
    </Dialog>
  );
}

function Summary({ made, model, template }: { made: CellMade; model: string; template: TemplateId }) {
  const t = useT();
  const sim = made.robot !== null;
  const index = made.plan.indexing;
  const saved = (name: string) => {
    const value = made.plan.vars.find(v => v.name === name)?.value;
    return value?.type === "number" ? value.value : null;
  };
  const depth = saved("CartonDepth");
  const carton = depth === null ? null : { depth, layers: saved("Layers") ?? 1 };
  const count = index ? index.rows * index.columns * (carton?.layers ?? 1) : 0;
  const madeItems = [
    sim ? t("templates.done.robot.sim", { model }) : t("templates.done.robot.none"),
    made.vision && t(made.vision.practice ? "templates.done.vision.practice" : "templates.done.vision.later", { job: `“${made.vision.job}”` }),
    saved("PouchAngle") !== null && t("templates.pack.edges.done", { angle: saved("PouchAngle")! }),
    carton && carton.depth > 0 && t("templates.carton.done", { ...carton, n: CLEARANCE }),
    made.plan.vars.some(v => v.name === "LogoReference") && t(sim ? "templates.pack.marked" : "templates.pack.referenceHint"),
    index ? t("templates.index.done", { n: count }) : made.plan.cartons && t(sim ? "templates.done.cartons.sim" : "templates.done.cartons.later", { job: `“${made.plan.cartons.job}”` }),
    t("templates.done.points", { names: made.points.join(", ") }),
    t("templates.done.program", { name: `“${made.plan.program.name}”` }),
    ...made.plan.more.map((more) => t("templates.done.more", { name: `“${more.name}”` })),
    t("templates.done.operator", { product: `“${made.plan.operator.product}”` }),
  ].filter((item): item is string => Boolean(item));
  const nextItems = sim
    ? [t("templates.done.sim.1"), t("templates.done.sim.2"), t(template === "feeder" ? "templates.feeder.run" : "templates.done.sim.3")]
    : [
        t("templates.done.real.connect"),
        t("templates.done.real.teach"),
        template === "tray" && t("templates.done.real.tray"),
        made.points.includes("BeltFrom") && t("templates.done.real.beltArea"),
        made.vision && t(template === "sort" ? "templates.done.real.vision" : "templates.done.real.visionBelt"),
        index && t("templates.index.mapping", {
          present: `${index.io}.${index.present}`, stopped: `${index.io}.${index.stopped}`,
          drive: index.drive === "plc" ? `${index.io}.${index.advance}` : index.conveyor,
        }),
        index ? t("templates.index.teach", { rows: index.rows, columns: index.columns }) : made.plan.cartons && t("templates.done.real.cartons"),
        t("templates.done.real.check"),
      ].filter((item): item is string => Boolean(item));
  return (
    <>
      <div className="tp-list-title">{t("templates.done.made")}</div>
      <ul className="tp-made">
        {madeItems.map((item) => (
          <li key={item}>
            <IconCheck size={16} aria-hidden />
            <span>{item}</span>
          </li>
        ))}
      </ul>
      <div className="tp-list-title">{t("templates.done.next")}</div>
      <ol className="tp-next">
        {nextItems.map((item) => (
          <li key={item}>{item}</li>
        ))}
      </ol>
    </>
  );
}
