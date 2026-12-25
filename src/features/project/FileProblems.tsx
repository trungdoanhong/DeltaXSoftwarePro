// The files that are damaged or cannot be saved, in front of whoever is at the app: on the
// workbench, and in shorter words on the operator screen. OWNER: ui-workspace.
import { useEffect, useRef, useState } from "react";
import { IconFileAlert } from "@tabler/icons-react";
import { api } from "../../api";
import type { FileProblem } from "../../api/types";
import { useT } from "../../i18n";
import { onCoreEvent } from "../../store/events";
import { ui } from "../../store/ui";
import "./project.css";

function useFileProblems(): FileProblem[] {
  const [problems, setProblems] = useState<FileProblem[]>([]);
  const serial = useRef(0);
  useEffect(() => {
    const load = () => {
      const ticket = ++serial.current;
      api.fileProblems().then(
        (next) => ticket === serial.current && setProblems(next),
        (e) => console.error("cannot read the list of damaged files", e),
      );
    };
    load();
    const off = [onCoreEvent("files", load), onCoreEvent("project", load)];
    return () => {
      serial.current++;
      off.forEach((stop) => stop());
    };
  }, []);
  return problems;
}

/** `operator`: tell whom to call instead of offering to put the message away. */
export function FileProblems({ operator = false }: { operator?: boolean }) {
  const t = useT();
  const problems = useFileProblems();
  if (problems.length === 0) return null;
  return (
    <ul className="pj-files" role="alert">
      {problems.map((p) => (
        <li key={p.id}>
          <IconFileAlert size={18} aria-hidden />
          <span className="selectable">
            {p.state.type === "damaged"
              ? t("project.files.damaged", { file: p.file, kept: p.state.keptAs })
              : t("project.files.notSaved", { file: p.file, reason: p.state.reason })}
            {operator && <strong> {t("project.files.tell")}</strong>}
          </span>
          {!operator && p.state.type === "damaged" && (
            <button type="button" className="btn sm" onClick={() => void api.fileProblemSeen(p.id).catch(ui.toastError)}>
              {t("project.files.seen")}
            </button>
          )}
        </li>
      ))}
    </ul>
  );
}
