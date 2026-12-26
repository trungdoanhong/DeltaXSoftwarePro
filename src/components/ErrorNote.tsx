// An error shown where it happened: plain words first, the technical detail on demand.
// OWNER: ui-core.
import { IconAlertTriangle } from "@tabler/icons-react";
import { useState, type ReactNode } from "react";
import type { ApiError } from "../api/types";
import { useT } from "../i18n";
import { errorText } from "./format";
import "./components.css";

interface Props {
  error: ApiError;
  /** Say it in these words, where the place knows better than the error's code what is missing. */
  text?: string;
  /** Extra controls on the right (Retry, Dismiss…). */
  actions?: ReactNode;
}

export function ErrorNote({ error, text: said, actions }: Props) {
  const t = useT();
  const [open, setOpen] = useState(false);
  const text = said ?? errorText(error, t);
  const hasDetail = error.message && error.message !== text;
  return (
    <div className="ui-error" role="alert">
      <div className="ui-error-main">
        <IconAlertTriangle size={16} aria-hidden />
        <span className="ui-error-text selectable">{text}</span>
        {hasDetail ? (
          <button type="button" className="ui-link" aria-expanded={open} onClick={() => setOpen(!open)}>
            {open ? t("core.hideDetails") : t("core.details")}
          </button>
        ) : null}
        {actions}
      </div>
      {open && hasDetail ? <p className="ui-error-detail selectable">{error.message}</p> : null}
    </div>
  );
}
