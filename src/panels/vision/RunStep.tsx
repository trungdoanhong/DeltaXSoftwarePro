// Step 5 — Run: is the job ready, and how a program uses it. OWNER: ui-vision.
import { IconCheck, IconCircleDashed, IconAlertTriangle } from "@tabler/icons-react";
import { useState } from "react";
import type { VisionJob } from "../../api/types";
import { useT } from "../../i18n";
import { programInsert } from "../../store/programInsert";
import { ui } from "../../store/ui";
import { openPanel } from "../../workspace/panels";
import { visionBeltExample, visionBinExample, visionExample } from "../program/examples";
import { newProgramWith } from "../program/programActions";
import { hasChecks } from "./checks";
import { beltMoves, beltWindow, detectLine, readsCodes, usageLines, type StepId, type StepState } from "./model";

interface Props {
  job: VisionJob;
  states: Record<StepId, StepState>;
  goTo: (step: StepId) => void;
}

const CHECKS: StepId[] = ["image", "calibration", "parts", "output"];

export function RunStep({ job, states, goTo }: Props) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  const ready = states.run !== "todo";
  const lines = usageLines(job);

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(lines.join("\n"));
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    } catch (e) {
      ui.toastError(e);
    }
  };
  const insert = () => {
    if (programInsert.insertLine(detectLine(job))) ui.toast("success", t("vision.run.inserted"));
    else ui.toast("info", t("vision.run.noProgram"));
  };
  const create = async () => {
    const source = { job: job.name, list: job.output.list };
    const made = job.bin
      ? await newProgramWith(t("program.example.visionBin.name"), (robot) =>
          visionBinExample(t, robot, { ...source, safeZ: Math.round(job.bin!.topZ + 20) }),
        )
      : beltMoves(job.belt)
      ? await newProgramWith(t("program.example.visionBelt.name"), (robot) =>
          visionBeltExample(t, robot, { ...source, window: beltWindow(job.belt!) }),
        )
      : await newProgramWith(t("program.example.vision.name"), (robot) => visionExample(t, robot, source));
    if (!made) return;
    openPanel("program");
    ui.toast("success", t("vision.run.created"));
  };

  return (
    <div className="vis-step">
      <div className="row">
        <span className={ready ? "chip ok" : "chip"}>{ready ? t("vision.run.ready") : t("vision.run.notReady")}</span>
      </div>
      <ul className="vis-checks">
        {CHECKS.map((step) => {
          const state = states[step];
          const Icon = state === "done" ? IconCheck : state === "warn" ? IconAlertTriangle : IconCircleDashed;
          return (
            <li key={step} data-state={state}>
              <Icon size={15} aria-hidden />
              <button type="button" className="ui-link" onClick={() => goTo(step)}>
                {t(`vision.run.check.${step}`)}
              </button>
            </li>
          );
        })}
      </ul>

      <div className="field">
        <span className="label">{t("vision.run.use")}</span>
        <pre className="vis-code selectable">{lines.join("\n")}</pre>
        <p className="vis-note">{t(beltMoves(job.belt) ? "vision.run.use.beltHint" : "vision.run.use.hint")}</p>
        {hasChecks(job.parts) ? <p className="vis-note">{t("vision.run.use.checksHint")}</p> : null}
        {readsCodes(job.parts) ? <p className="vis-note">{t("vision.run.use.codesHint")}</p> : null}
        {job.bin ? <p className="vis-note">{t("vision.run.use.binHint")}</p> : null}
        <div className="row vis-wrap">
          <button type="button" className="btn sm" onClick={() => void copy()}>
            {copied ? t("common.copied") : t("common.copy")}
          </button>
          <button type="button" className="btn sm" onClick={insert}>
            {t("vision.run.insert")}
          </button>
        </div>
      </div>

      <div className="field">
        <div className="row">
          <button type="button" className="btn primary sm" disabled={!ready} onClick={() => void create()}>
            {t("vision.run.create")}
          </button>
        </div>
        <p className="vis-note">{t("vision.run.create.hint")}</p>
      </div>
    </div>
  );
}
