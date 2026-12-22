import { Spinner } from "../../components/Spinner";
import { useT } from "../../i18n";

interface Props {
  moving: boolean;
  position?: "unknown" | "unverified" | "trusted";
}

// Stack the localized labels in one grid cell so motion never reflows the controls.
export function MotionStatus({ moving, position }: Props) {
  const t = useT();
  return (
    <span className="ctl-motion-status" role="status">
      <span className="chip accent" aria-hidden={!moving}>
        <Spinner size={11} />
        {t("control.moving")}
      </span>
      {position && <>
        <span className="chip" aria-hidden={moving || position !== "unknown"} title={t("control.positionUnknownHint")}>
          {t("control.positionUnknown")}
        </span>
        <span className="chip warn" aria-hidden={moving || position !== "unverified"} title={t("control.positionUnverifiedHint")}>
          {t("control.positionUnverified")}
        </span>
      </>}
    </span>
  );
}
