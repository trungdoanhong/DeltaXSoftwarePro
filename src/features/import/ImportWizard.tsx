// Import from the legacy Delta X Software (2.0). Shown when ui.importOpen:
//   1. find the old settings.ini (or let the operator point at it),
//   2. choose which old project to bring over, optionally with program files,
//   3. import → a report of what came across and what did not, with reasons.
// The old app's files are only read. This always-mounted component also shows the small
// first-run offer when old data is found.
// OWNER: ui-workspace.
import { useCallback, useEffect, useState } from "react";
import {
  IconAlertTriangle,
  IconCircleCheck,
  IconFile,
  IconFileImport,
  IconFolderSearch,
  IconLoader2,
  IconPlus,
  IconShieldCheck,
  IconX,
} from "@tabler/icons-react";
import { api } from "../../api";
import { toApiError } from "../../api/errors";
import type { ApiError, ImportItem, LegacyImportReport, LegacyScan } from "../../api/types";
import { useT } from "../../i18n";
import { flushLayoutSave } from "../../screens/workbench/layoutStore";
import { useAccess } from "../access/accessStore";
import { useApp } from "../../store/app";
import { ui, useUi } from "../../store/ui";
import { patchSettings } from "../settings/settingsStore";
import { Dialog } from "../ui/Dialog";
import "./import.css";

/** Program file types the importer copies along. */
export const PROGRAM_EXTENSIONS = ["gcode", "gscript", "nc", "dtgc", "txt"];

type Step =
  | { at: "scanning" }
  | { at: "notFound"; scan: LegacyScan | null; error: ApiError | null }
  | { at: "choose"; scan: LegacyScan }
  | { at: "importing"; scan: LegacyScan }
  | { at: "done"; report: LegacyImportReport };

export function baseName(path: string): string {
  return path.split(/[\\/]/).pop() || path;
}

export function ImportWizard() {
  const open = useUi((s) => s.importOpen);
  // The start screen shows the offer in its own flow, where it covers nothing; the operator
  // screen is not the place for it.
  const floats = useUi((s) => s.view === "workbench");
  return (
    <>
      {open && <Wizard />}
      {floats ? <ImportOffer /> : null}
    </>
  );
}

function Wizard() {
  const t = useT();
  const [step, setStep] = useState<Step>({ at: "scanning" });
  const [project, setProject] = useState<string | null>(null);
  const [files, setFiles] = useState<string[]>([]);
  const [failure, setFailure] = useState<ApiError | null>(null);

  const scan = useCallback(async (path?: string) => {
    setStep({ at: "scanning" });
    setFailure(null);
    try {
      const result = await api.importLegacyScan(path);
      if (result.found && result.projects.length > 0) {
        setProject(result.projects[0].name);
        setStep({ at: "choose", scan: result });
      } else {
        setStep({ at: "notFound", scan: result, error: null });
      }
    } catch (e) {
      setStep({ at: "notFound", scan: null, error: toApiError(e) });
    }
  }, []);

  useEffect(() => {
    void scan();
  }, [scan]);

  const pickSettingsFile = async () => {
    try {
      const picked = await api.pickFiles({ title: t("import.pick.title"), extensions: ["ini"] });
      if (picked.length > 0) await scan(picked[0]);
    } catch (e) {
      ui.toastError(e);
    }
  };

  const addProgramFiles = async () => {
    try {
      const picked = await api.pickFiles({ title: t("import.programs.pick"), extensions: PROGRAM_EXTENSIONS, multiple: true });
      setFiles((current) => [...current, ...picked.filter((p) => !current.includes(p))]);
    } catch (e) {
      ui.toastError(e);
    }
  };

  const runImport = async (found: LegacyScan) => {
    if (!project) return;
    setFailure(null);
    setStep({ at: "importing", scan: found });
    flushLayoutSave(); // the import opens another project: write this one's layout first
    try {
      const report = await api.importLegacy({ path: found.path, project, programFiles: files });
      setStep({ at: "done", report });
    } catch (e) {
      setFailure(toApiError(e));
      setStep({ at: "choose", scan: found });
    }
  };

  const finish = () => {
    ui.closeImport();
    ui.showWorkbench();
  };

  const stepNumber = step.at === "done" ? 3 : step.at === "choose" || step.at === "importing" ? 2 : 1;
  const busy = step.at === "importing";

  return (
    <Dialog
      open
      title={t("import.title")}
      onClose={step.at === "done" ? finish : ui.closeImport}
      width={620}
      busy={busy}
      strict
      className="imp-dialog"
      footer={
        step.at === "done" ? (
          <>
            <span className="ws-foot-note">{t("import.untouched")}</span>
            <button type="button" className="btn primary" data-autofocus onClick={finish}>
              {t("import.done.open")}
            </button>
          </>
        ) : step.at === "choose" || step.at === "importing" ? (
          <>
            <span className="ws-foot-note">{t("import.untouched")}</span>
            <button type="button" className="btn" onClick={ui.closeImport} disabled={busy}>
              {t("common.cancel")}
            </button>
            <button type="button" className="btn primary" disabled={busy || !project} onClick={() => void runImport(step.scan)}>
              {busy && <IconLoader2 size={14} className="ws-spin" />}
              {busy ? t("import.importing") : t("import.run")}
            </button>
          </>
        ) : (
          <button type="button" className="btn" onClick={ui.closeImport}>
            {t("common.close")}
          </button>
        )
      }
    >
      <ol className="imp-steps" aria-label={t("import.steps")}>
        {["import.step.find", "import.step.choose", "import.step.result"].map((key, index) => (
          <li
            key={key}
            className={index + 1 === stepNumber ? "is-current" : index + 1 < stepNumber ? "is-done" : ""}
            aria-current={index + 1 === stepNumber ? "step" : undefined}
          >
            <span className="imp-step-n">{index + 1}</span>
            {t(key)}
          </li>
        ))}
      </ol>

      {step.at === "scanning" && (
        <div className="imp-center" role="status">
          <IconLoader2 size={22} className="ws-spin" aria-hidden />
          <div>{t("import.scanning")}</div>
        </div>
      )}

      {step.at === "notFound" && (
        <div className="imp-center">
          <IconFolderSearch size={28} stroke={1.5} aria-hidden />
          <div className="imp-center-title">{t("import.notFound.title")}</div>
          <div className="imp-center-hint">
            {step.error ? t(`error.${step.error.code}`) : t("import.notFound.hint")}
          </div>
          <button type="button" className="btn primary" data-autofocus onClick={() => void pickSettingsFile()}>
            <IconFile size={15} /> {t("import.pick")}
          </button>
          <div className="imp-untouched">
            <IconShieldCheck size={14} aria-hidden /> {t("import.untouched")}
          </div>
        </div>
      )}

      {(step.at === "choose" || step.at === "importing") && (
        <>
          <div className="imp-source">
            <span className="muted">{t("import.source")}</span>
            <code className="imp-path selectable" title={step.scan.path ?? ""}>
              {step.scan.path}
            </code>
            <button type="button" className="btn ghost sm" onClick={() => void pickSettingsFile()} disabled={busy}>
              {t("import.pick.other")}
            </button>
          </div>

          <div className="imp-label" id="imp-project-label">
            {t("import.choose")}
          </div>
          <div className="imp-projects" role="radiogroup" aria-labelledby="imp-project-label">
            {step.scan.projects.map((p) => (
              <label key={p.name} className={`imp-project${project === p.name ? " is-on" : ""}`}>
                <input
                  type="radio"
                  name="imp-project"
                  checked={project === p.name}
                  disabled={busy}
                  onChange={() => setProject(p.name)}
                />
                <span className="imp-project-body">
                  <span className="imp-project-name">{p.name}</span>
                  <span className="imp-project-meta">
                    {t(p.devices.length === 1 ? "import.project.devices.one" : "import.project.devices", { n: p.devices.length })} ·{" "}
                    {t(p.variableCount === 1 ? "import.project.variables.one" : "import.project.variables", { n: p.variableCount })}
                  </span>
                  {p.devices.length > 0 && (
                    <span className="imp-devices">
                      {p.devices.map((d) => (
                        <span key={d} className="chip">
                          {d}
                        </span>
                      ))}
                    </span>
                  )}
                </span>
              </label>
            ))}
          </div>

          <div className="imp-label">{t("import.programs")}</div>
          <div className="imp-hint">{t("import.programs.hint")}</div>
          {files.length > 0 && (
            <ul className="imp-files">
              {files.map((file) => (
                <li key={file} title={file}>
                  <IconFile size={14} aria-hidden />
                  <span className="imp-file-name">{baseName(file)}</span>
                  <button
                    type="button"
                    className="ws-icon-btn sm"
                    disabled={busy}
                    aria-label={t("import.programs.remove", { name: baseName(file) })}
                    title={t("common.remove")}
                    onClick={() => setFiles((current) => current.filter((f) => f !== file))}
                  >
                    <IconX size={12} />
                  </button>
                </li>
              ))}
            </ul>
          )}
          <button type="button" className="btn sm" onClick={() => void addProgramFiles()} disabled={busy}>
            <IconPlus size={14} /> {t("import.programs.add")}
          </button>

          {step.scan.notes.length > 0 && (
            <ul className="imp-notes">
              {step.scan.notes.map((note) => (
                <li key={note}>{note}</li>
              ))}
            </ul>
          )}

          {failure && (
            <div className="ws-note bad imp-failure" role="alert">
              <IconAlertTriangle size={16} aria-hidden />
              <div>
                <div>{t("import.failed", { reason: t(`error.${failure.code}`) })}</div>
                <div className="muted small selectable">{failure.message}</div>
              </div>
            </div>
          )}
        </>
      )}

      {step.at === "done" && <Report report={step.report} />}
    </Dialog>
  );
}

function Report({ report }: { report: LegacyImportReport }) {
  const t = useT();
  return (
    <>
      <div className="ws-note ok">
        <IconCircleCheck size={16} aria-hidden />
        <div>{t("import.done.title", { name: report.project.name })}</div>
      </div>
      <ReportList title={t("import.done.imported", { n: report.imported.length })} items={report.imported} tone="ok" empty={t("import.done.nothing")} />
      {report.skipped.length > 0 && (
        <ReportList title={t("import.done.skipped", { n: report.skipped.length })} items={report.skipped} tone="warn" hint={t("import.done.skipped.hint")} />
      )}
    </>
  );
}

function ReportList({
  title,
  items,
  tone,
  hint,
  empty,
}: {
  title: string;
  items: ImportItem[];
  tone: "ok" | "warn";
  hint?: string;
  empty?: string;
}) {
  const t = useT();
  const kindLabel = (kind: string) => {
    const key = `import.kind.${kind}`;
    const label = t(key);
    return label === key ? kind : label;
  };
  return (
    <section className="imp-report">
      <h3 className="imp-label">{title}</h3>
      {hint && <div className="imp-hint">{hint}</div>}
      {items.length === 0 ? (
        <div className="imp-hint">{empty}</div>
      ) : (
        <ul className="imp-items">
          {items.map((item, index) => (
            <li key={`${item.kind}-${item.name}-${index}`}>
              <span className={`chip ${tone}`}>{kindLabel(item.kind)}</span>
              <span className="imp-item-name selectable">{item.name}</span>
              <span className="imp-item-detail selectable">{item.detail}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/**
 * First run only: when old data is found, a small card offers to import it. It never
 * blocks; answering either way (or opening the wizard some other way) settles it for good.
 */
/** Offers once to bring the old app's projects over: floating over the workbench, or as a card in the start screen. */
export function ImportOffer({ inline = false }: { inline?: boolean }) {
  const t = useT();
  const offered = useApp((s) => s.settings?.legacyImportOffered);
  const importOpen = useUi((s) => s.importOpen);
  const [found, setFound] = useState<LegacyScan | null>(null);
  // The old app's data is on the computer that runs the app: not offered in a browser.
  const atTheApp = useAccess((s) => s.status?.door === "local");

  useEffect(() => {
    if (offered !== false || !atTheApp) return;
    let alive = true;
    api.importLegacyScan().then(
      (scan) => {
        if (alive && scan.found && scan.projects.length > 0) setFound(scan);
      },
      () => {
        // A failed background scan is not worth interrupting anyone for.
      },
    );
    return () => {
      alive = false;
    };
  }, [offered, atTheApp]);

  const settle = useCallback(() => {
    setFound(null);
    void patchSettings((s) => ({ ...s, legacyImportOffered: true }));
  }, []);

  useEffect(() => {
    if (found && importOpen) settle();
  }, [found, importOpen, settle]);

  if (!found || offered !== false || importOpen) return null;
  return (
    <aside className={inline ? "imp-offer is-inline card" : "imp-offer"} role="status" aria-label={t("import.offer.title")}>
      <IconFileImport size={20} stroke={1.6} aria-hidden />
      <div className="imp-offer-body">
        <div className="imp-offer-title">{t("import.offer.title")}</div>
        <div className="imp-offer-text">{t("import.offer.text", { n: found.projects.length })}</div>
        <div className="row">
          <button
            type="button"
            className="btn primary sm"
            onClick={() => {
              settle();
              ui.openImport();
            }}
          >
            {t("import.offer.yes")}
          </button>
          <button type="button" className="btn ghost sm" onClick={settle}>
            {t("import.offer.later")}
          </button>
        </div>
      </div>
      <button type="button" className="ws-icon-btn sm" onClick={settle} aria-label={t("common.close")} title={t("common.close")}>
        <IconX size={13} />
      </button>
    </aside>
  );
}
