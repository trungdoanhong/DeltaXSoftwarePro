// The problems the checker found, errors first. Click one to go to its line.
// OWNER: ui-program.
import { IconAlertTriangle, IconCircleCheck, IconCircleX, IconInfoCircle } from "@tabler/icons-react";
import { diagnosticText } from "../../i18n/diagnosticsVi";
import { useMemo } from "react";
import type { Diagnostic } from "../../api/types";
import { useT } from "../../i18n";
import { sortDiagnostics } from "./docSession";

interface Props {
  diagnostics: readonly Diagnostic[];
  /** The text is still being checked for the first time. */
  pending: boolean;
  onJump: (line: number, column: number) => void;
}

function SeverityIcon({ severity }: { severity: Diagnostic["severity"] }) {
  if (severity === "error") return <IconCircleX size={15} className="pg-problem-icon error" aria-hidden />;
  if (severity === "warning") return <IconAlertTriangle size={15} className="pg-problem-icon warning" aria-hidden />;
  return <IconInfoCircle size={15} className="pg-problem-icon info" aria-hidden />;
}

export function ProblemsList({ diagnostics, pending, onJump }: Props) {
  const t = useT();
  const sorted = useMemo(() => sortDiagnostics(diagnostics), [diagnostics]);
  if (sorted.length === 0) {
    return (
      <div className="pg-pane-empty">
        {pending ? null : <IconCircleCheck size={16} className="pg-problem-icon ok" aria-hidden />}
        {pending ? t("program.problems.checking") : t("program.problems.none")}
      </div>
    );
  }
  return (
    <ul className="pg-problems" aria-label={t("program.problems.title")}>
      {sorted.map((d, index) => (
        <li key={`${d.line}:${d.column}:${d.code}:${index}`}>
          <button type="button" className="pg-problem" onClick={() => onJump(d.line, d.column)}>
            <SeverityIcon severity={d.severity} />
            <span className="pg-problem-text">
              <span className="pg-sr-only">{t(`program.severity.${d.severity}`)}: </span>
              {diagnosticText(d)}
            </span>
            <span className="pg-problem-code">{d.code}</span>
            <span className="pg-problem-line">{t("program.lineShort", { n: d.line })}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}
