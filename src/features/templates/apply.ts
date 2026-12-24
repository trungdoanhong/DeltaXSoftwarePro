// Putting a template's plan into a project that was just created: a simulated robot or
// none, the Vision job, the taught points, the program, the operator screen. Every step is
// a call the user could have made by hand in the app.
// OWNER: ui-templates.
import { pouchCamera, pouchJob, packingRig } from "./packing";
import { api } from "../../api";
import type { BeltSensor, DeviceInfo, ProfileInfo, VisionJob } from "../../api/types";
import { beltMoves, beltWindow, emptyJob } from "../../panels/vision/model";
import { FEEDER_PROFILE, answersProblem, buildPlan, practiceOf, unnamedKinds, type CartonsPlan, type CellPlan, type CellTemplateId, type PlanVision, type TemplateAnswers } from "./plan";

type Translate = (key: string, vars?: Record<string, string | number>) => string;

export interface CellChoice {
  template: CellTemplateId;
  /** The robot model (a profile id) the positions are written for. */
  profile: ProfileInfo;
  /** Add and connect a simulated robot of that model. */
  simulate: boolean;
  answers: TemplateAnswers;
  exam?: boolean;
}

/** What was put into the project, for the summary. */
export interface CellMade {
  plan: CellPlan;
  /** The simulated robot; null when the user connects a real one later. */
  robot: DeviceInfo | null;
  /** The Vision job the program reads, and whether it is the ready-made practice job. */
  vision: { job: string; practice: boolean } | null;
  /** Names of the taught points, in order. */
  points: string[];
}

/** The word a program uses for the first robot of a project. */
const FIRST_ROBOT = "robot0";

/** The job a camera template reads when the camera is set up later. */
const LATER_JOB: Record<"table" | "belt", string> = { table: "Parts", belt: "Belt" };

/** What a plan needs to know about a Vision job. */
export function visionOf(job: VisionJob, kinds = job.parts.map((part) => ({ type: part.id, name: part.name }))): PlanVision {
  return {
    job: job.name,
    jobId: job.id || null,
    list: job.output.list,
    kinds,
    window: beltMoves(job.belt) ? beltWindow(job.belt) : null,
  };
}

/**
 * The cartons' belt of a packing cell: a job without a camera. On the simulator its sensor
 * is an input of a simulated I/O module that practice cartons pass; for a real cell the
 * sensor is chosen later in Vision.
 */
async function makeCartons(cartons: CartonsPlan, simulate: boolean, indexing: CellPlan["indexing"], t: Translate): Promise<void> {
  let sensor: BeltSensor | null = null;
  let conveyor: string | null = null;
  if (simulate) {
    const io = await api.startDemo("modbus-io");
    if (indexing) {
      conveyor = (await api.startDemo("x-conveyor")).config.id;
      if (io.config.id !== indexing.io || conveyor !== indexing.conveyor) throw new Error(t("templates.index.devices"));
    }
    await api.setDeviceSignals(io.config.id, {
      pollMs: 20,
      lowWordFirst: false,
      signals: [{ name: cartons.signal, area: "discreteInput", address: cartons.input, data: "u16" }],
    });
    sensor = {
      signal: `${io.config.id}.${cartons.signal}`,
      falling: false,
      practice: { everyMm: cartons.every, lengthMm: cartons.length },
    };
  }
  const job = emptyJob(cartons.job);
  await api.visionSaveJob({
    ...job,
    belt: { velocity: [cartons.speed, 0], encoder: null, conveyor, encoderScale: 1, sensor },
    output: { ...job.output, list: cartons.list, order: "firstToLeave" },
  });
}

/** Fill the open (new, empty) project from a template. Rejects with the API's error. */
export async function fillProject(choice: CellChoice, t: Translate): Promise<CellMade> {
  const { template, profile, simulate, answers } = choice;
  let robot: DeviceInfo | null = null;
  const packing = template === "pack" ? answers.packing : undefined;
  const rig = packingRig(profile.id);
  const problem = answersProblem(template, answers, profile.workspace, profile.geometry);
  if (problem) throw new Error(t(problem));
  if (template === "pack" && answers.indexing && (answers.indexing.drive === "practice") !== simulate) {
    throw new Error(t("templates.index.devices"));
  }
  if (template === "pack" && (packing || answers.logoReference !== undefined || answers.pouchAngle !== undefined)) {
    if (!rig || simulate !== !!packing) throw new Error(t("templates.pack.axes"));
  }
  if (template === "feeder" || packing) {
    if (!simulate || !rig || (template === "feeder" && profile.id !== FEEDER_PROFILE)) throw new Error(t("templates.feeder.only"));
    const sim = await api.quickConnect({ type: "simulated", model: rig.model }, profile.id);
    robot = await api.updateDevice({
      ...sim.config, options: { ...sim.config.options, extraAxes: 1, tableZ: rig.tableZ },
    });
  } else if (simulate) {
    robot = await api.startDemo(profile.id);
  }

  let vision: PlanVision | null = null;
  const practice = practiceOf(template);
  if (practice) {
    if (simulate) {
      let job = await api.visionPractice(practice === "belt");
      if (packing && job.camera) {
        await api.visionSetCameraSettings(pouchCamera(job.camera, packing));
        job = await api.visionSaveJob(pouchJob(job, packing, answers.pouchAngle === undefined));
      }
      vision = visionOf(job);
    } else {
      const job = await api.visionSaveJob(emptyJob(LATER_JOB[practice]));
      vision = visionOf(job, practice === "table" ? unnamedKinds(t, answers.kinds) : []);
    }
  }

  const plan = buildPlan(
    template,
    t,
    { id: robot?.config.id ?? FIRST_ROBOT, profile: profile.id, workspace: profile.workspace, geometry: profile.geometry, tools: profile.tools },
    answers,
    vision,
  );
  for (const item of plan.vars) await api.setVar(item.name, item.value, item.persistent);

  if (choice.exam && template === "feeder" && robot && vision) {
    // Supply only the training rig and variables. No solution or start list.
    await api.setVar("AcademyExam", { type: "number", value: 1 }, true);
    return { plan, robot, vision: { job: vision.job, practice: true }, points: [] };
  }
  if (plan.cartons) await makeCartons(plan.cartons, simulate, plan.indexing, t);

  const program = await api.createProgram(plan.program.name, plan.program.source);
  if (robot) await api.setProgramDevice(program.id, robot.config.id);
  const programs = [program.id];
  for (const more of plan.more) programs.push((await api.createProgram(more.name, more.source)).id);
  await api.setProjectStartList(programs);

  const setup = await api.setOperatorSetup({
    ...(await api.operatorSetup()),
    products: [{ id: "", name: plan.operator.product, programs, code: "", jobs: [] }],
    product: null,
    values: plan.operator.values,
    inputs: plan.operator.inputs,
    camera: plan.operator.camera,
  });
  const product = setup.products[0]?.id;
  if (product && setup.product !== product) await api.operatorSelectProduct(product);
  await api.setProductionSetup({ ...(await api.productionSetup()), countVar: plan.countVar });

  return {
    plan,
    robot,
    vision: vision ? { job: vision.job, practice: simulate } : null,
    points: plan.vars.filter((item) => item.value.type === "point3").map((item) => item.name),
  };
}
