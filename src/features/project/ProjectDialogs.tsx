// "New project" and "Rename project" dialogs. Global (rendered by the always-mounted
// palette host) so the project menu and the palette open the same thing.
// OWNER: ui-workspace.
import { useEffect, useState } from "react";
import { api } from "../../api";
import { isApiError } from "../../api/errors";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { ui } from "../../store/ui";
import { Dialog } from "../ui/Dialog";
import { flushLayoutSave } from "../../screens/workbench/layoutStore";
import { projectUi, useProjectUi } from "./projectActions";

/** Why a project name cannot be used, as an i18n key; null when it is fine. */
export function projectNameProblem(name: string): string | null {
  const trimmed = name.trim();
  if (!trimmed) return "project.name.empty";
  if (/[\\/:*?"<>|]/.test(trimmed)) return "project.name.chars";
  if (trimmed.length > 80) return "project.name.long";
  return null;
}

export function ProjectDialogs() {
  const dialog = useProjectUi((s) => s.dialog);
  return (
    <>
      {dialog === "new" && <NameDialog mode="new" />}
      {dialog === "rename" && <NameDialog mode="rename" />}
    </>
  );
}

function NameDialog({ mode }: { mode: "new" | "rename" }) {
  const t = useT();
  const project = useApp((s) => s.project);
  const projectsDir = useApp((s) => s.appInfo?.projectsDir ?? "");
  const [name, setName] = useState(mode === "rename" ? (project?.name ?? "") : "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const problem = projectNameProblem(name);
  const unchanged = mode === "rename" && name.trim() === project?.name;

  useEffect(() => setError(null), [name]);

  const submit = async () => {
    if (problem || busy) return;
    if (unchanged) {
      projectUi.close();
      return;
    }
    setBusy(true);
    try {
      if (mode === "new") {
        flushLayoutSave(); // the open project's layout goes out before the switch
        const created = await api.newProject(name.trim());
        ui.showWorkbench();
        ui.toast("success", t("project.created", { name: created.name }));
      } else {
        await api.renameProject(name.trim());
      }
      projectUi.close();
    } catch (e) {
      // Shown next to the field: the operator fixes the name and tries again.
      setError(isApiError(e) && e.code === "conflict" ? t("project.name.taken") : isApiError(e) ? t(`error.${e.code}`) : String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      title={t(mode === "new" ? "project.new.title" : "project.rename.title")}
      onClose={projectUi.close}
      busy={busy}
      width={440}
      footer={
        <>
          <button type="button" className="btn" onClick={projectUi.close} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void submit()} disabled={busy || problem !== null}>
            {t(mode === "new" ? "project.new.create" : "common.rename")}
          </button>
        </>
      }
    >
      <div className="field">
        <label htmlFor="ws-project-name">{t("project.name")}</label>
        <input
          id="ws-project-name"
          className="input"
          data-autofocus
          value={name}
          maxLength={120}
          autoComplete="off"
          spellCheck={false}
          placeholder={t("project.name.placeholder")}
          onChange={(e) => setName(e.target.value)}
          onFocus={(e) => e.target.select()}
          onKeyDown={(e) => {
            if (e.key === "Enter") void submit();
          }}
          aria-invalid={Boolean(error) || (name !== "" && problem !== null)}
        />
        {name !== "" && problem && <div className="ws-field-error">{t(problem)}</div>}
        {error && <div className="ws-field-error">{error}</div>}
      </div>
      {mode === "new" && (
        <div className="ws-hint selectable">{t("project.new.hint", { dir: projectsDir })}</div>
      )}
    </Dialog>
  );
}
