// "New project" (the template wizard) and "Rename project". Global (rendered by the
// always-mounted palette host) so the project menu and the palette open the same thing.
// OWNER: ui-workspace.
import { useEffect, useState } from "react";
import { errorText } from "../../components/format";
import { api } from "../../api";
import { hasCode, toApiError } from "../../api/errors";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { Dialog } from "../../components/Dialog";
import { NewProjectWizard } from "../templates/NewProjectWizard";
import { projectNameProblem } from "./names";
import { projectUi, useProjectUi } from "./projectActions";

export { projectNameProblem };

export function ProjectDialogs() {
  const dialog = useProjectUi((s) => s.dialog);
  return (
    <>
      {dialog === "new" && <NewProjectWizard onClose={projectUi.close} />}
      {dialog === "rename" && <RenameDialog />}
    </>
  );
}

function RenameDialog() {
  const t = useT();
  const project = useApp((s) => s.project);
  const [name, setName] = useState(project?.name ?? "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const problem = projectNameProblem(name);
  const unchanged = name.trim() === project?.name;

  useEffect(() => setError(null), [name]);

  const submit = async () => {
    if (problem || busy) return;
    if (unchanged) {
      projectUi.close();
      return;
    }
    setBusy(true);
    try {
      await api.renameProject(name.trim());
      projectUi.close();
    } catch (e) {
      // Shown next to the field: the operator fixes the name and tries again.
      setError(hasCode(e, "conflict") ? t("project.name.taken") : errorText(toApiError(e), t));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open
      title={t("project.rename.title")}
      onClose={projectUi.close}
      busy={busy}
      width={440}
      footer={
        <>
          <button type="button" className="btn" onClick={projectUi.close} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void submit()} disabled={busy || problem !== null}>
            {t("common.rename")}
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
    </Dialog>
  );
}
