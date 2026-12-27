// A note for the tray dialog: boxes stacked in layers by a six-joint arm are another job than
// one flat grid of places, and Delta X Pallet writes it whole. OWNER: ui-plugins.
import { IconInfoCircle } from "@tabler/icons-react";
import { useT } from "../../i18n";
import { useApp } from "../../store/app";
import { pathsUi } from "../paths/pathsUi";
import { localText } from "./bridge";
import { openPlugin, useProgramWriters } from "./catalog";

export function PalletInstead() {
  const t = useT();
  const lang = useApp((s) => s.settings?.language ?? "en");
  const pallet = useProgramWriters().find((p) => p.manifest.id === "com.deltaxrobot.pallet");
  if (!pallet) return null;
  return (
    <div className="ws-note">
      <IconInfoCircle size={16} aria-hidden />
      <span className="grow">{t("paths.tray.stacking")}</span>
      <button
        type="button"
        className="btn sm"
        onClick={() => {
          pathsUi.close();
          openPlugin(pallet, lang);
        }}
      >
        {localText(pallet.manifest.name, lang)}
      </button>
    </div>
  );
}
