import { IconDownload } from "@tabler/icons-react";
import { useState } from "react";
import { api, isTauri, type DeviceId, type HomeBoard, type HomePaper, type HomePrint } from "../../api";
import { stopEverything } from "../../features/stop/stop";
import { Dialog } from "../../features/ui/Dialog";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import rig from "../../../shared/vision/elbot-rig.png";
import { spec, papers, maxSquare } from "../../../shared/vision/boards";
import { defaults, saveBoard, withPaper, type HomeSettings } from "./homePrint";

interface Props {
  device: DeviceId;
  settings: HomeSettings;
  change(next: HomeSettings): void;
  close(): void;
}

export function HomeBoards({ device, settings, change, close }: Props) {
  const t = useT();
  const [saving, setSaving] = useState(false);
  const { paper, squares } = settings;

  async function save(board: HomeBoard, format: HomePrint["format"]) {
    setSaving(true);
    try {
      const request = { board, paper: paper[board], squares, format };
      const dest = await saveBoard(api, device, request, t(`vh.print.${board}`));
      if (!dest) return;
      if (isTauri) ui.toast("success", t("vh.print.saved"), dest);
      else ui.toast("info", t("vh.print.mock"));
    } catch (e) {
      ui.toastError(e);
    } finally {
      setSaving(false);
    }
  }

  return (
    <Dialog open width={740} className="vh vh-print" title={t("vh.print.title")} onClose={close}
      onEscape={() => { close(); void stopEverything(); }}
      footer={<>
        <button type="button" className="btn" disabled={saving} onClick={() => change(defaults)}>{t("vh.print.reset")}</button>
        <button type="button" className="btn primary" onClick={close}>{t("common.close")}</button>
      </>}>
      <div className="vh-rig">
        <img src={rig} alt="" />
        <div>
          <h3>{t("vh.print.mount", { n: spec.grid })}</h3>
          <p>{t("vh.print.rig")}</p>
          <span>{t("vh.print.sync")}</span>
        </div>
      </div>
      {(["base", "wrist"] as const).map((board) => {
        const size = squares[board];
        const max = maxSquare(board, paper[board]);
        const title = t(`vh.print.${board}`);
        return (
          <section key={board} className="vh-sheet" aria-label={title}>
            <div><h3>{title}</h3><span>{size * spec.grid} × {size * spec.grid} mm</span></div>
            <label>{t("vh.print.paper")}
              <select className="input" value={paper[board]} disabled={saving}
                onChange={(e) => change(withPaper(settings, board, e.target.value as HomePaper))}>
                {papers.map((p) => <option key={p}>{p}</option>)}
              </select>
            </label>
            <label>{t("vh.print.square")}
              <select className="input" value={size} disabled={saving}
                onChange={(e) => change({ ...settings, squares: { ...squares, [board]: Number(e.target.value) } })}>
                {Array.from({ length: max - spec.minSquare + 1 }, (_, i) => (
                  <option key={i} value={max - i}>{max - i} mm</option>
                ))}
              </select>
            </label>
            <div className="vh-formats">
              {(["pdf", "svg"] as const).map((format) => (
                <button key={format} type="button" className="btn" disabled={saving}
                  aria-label={`${title} · ${format.toUpperCase()}`} onClick={() => void save(board, format)}>
                  <IconDownload size={15} aria-hidden />{format.toUpperCase()}
                </button>
              ))}
            </div>
          </section>
        );
      })}
      <div className="vh-print-note">{t("vh.print.check")}</div>
    </Dialog>
  );
}
