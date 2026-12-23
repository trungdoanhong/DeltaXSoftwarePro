import { NumberField } from "../../components/NumberField";
import { useT } from "../../i18n";
import { indexingDefaults, type Indexing } from "./indexing";
import { packFields, type Packing } from "./packing";
import { CARTONS } from "./plan";

export function CartonMode({ value, simulate, packing, change }: {
  value?: Indexing;
  simulate: boolean;
  packing?: Packing;
  change(value?: Indexing): void;
}) {
  const t = useT();
  const set = (patch: Partial<Indexing>) => value && change({ ...value, ...patch });
  const field = (key: "io" | "conveyor" | "present" | "stopped" | "advance") =>
    <label>{t("templates.index." + (key === "conveyor" ? "driveId" : key))}
      <input className="input" value={value?.[key]} spellCheck={false}
        onChange={e => set({ [key]: e.target.value })}/>
    </label>;
  const numeric = (key: "speed" | "timeout", max: number) => {
    const label = t("templates.index." + key);
    return <label>{label}
      <NumberField label={label} width="100%" min={1} max={max} integer value={value?.[key] || null}
        onChange={n => set({ [key]: n ?? 0 })}/>
    </label>;
  };
  const grid = packing ?? value;
  return <>
    <label htmlFor="tp-mode">{t("templates.index.mode")}</label>
    <select id="tp-mode" className="input" value={value ? "indexing" : "continuous"}
      onChange={e => change(e.target.value === "indexing" ? indexingDefaults(simulate) : undefined)}>
      <option value="continuous">{t("templates.index.continuous")}</option>
      <option value="indexing">{t("templates.index.indexing")}</option>
    </select>
    {!value || !grid ? <>
      <div className="tp-note">{t("templates.pack.ask")}</div>
      <div className="tp-note">
        {simulate ? t("templates.pack.sim", { input: CARTONS.input, every: CARTONS.every }) : t("templates.pack.real")}
      </div>
    </> : <>
      <div className="tp-note">{t(simulate ? "templates.index.practice" : "templates.index.site",
        { n: grid.rows * grid.columns })}</div>
      {!simulate && <>
        <label htmlFor="tp-drive">{t("templates.index.drive")}</label>
        <select id="tp-drive" className="input" value={value.drive} onChange={e => {
          const drive = e.target.value === "plc" ? "plc" : "conveyor";
          set({ drive });
        }}>
          <option value="plc">{t("templates.index.plc")}</option>
          <option value="conveyor">{t("templates.index.conveyor")}</option>
        </select>
        <div className="tp-note">{t(value.drive === "plc" ? "templates.index.plcHint" : "templates.index.conveyorHint")}</div>
      </>}
      <div className="pack-fields">
        {!simulate && <>
          {field("io")}{field("present")}{field("stopped")}
          {field(value.drive === "plc" ? "advance" : "conveyor")}
        </>}
        {!packing && (["rows", "columns"] as const).map(key =>
          <label key={key}>{t("pack." + key)}
            <select className="input" value={value[key]} onChange={e => set({ [key]: Number(e.target.value) })}>
              {packFields[key].map(n => <option key={n}>{n}</option>)}
            </select>
          </label>)}
        {!packing && value.drive === "practice" && <label>{t("templates.index.speed")}
          <select className="input" value={value.speed} onChange={e => set({ speed: Number(e.target.value) })}>
            {packFields.outfeed.map(n => <option key={n}>{n}</option>)}
          </select>
        </label>}
        {value.drive === "conveyor" && numeric("speed", 500)}
        {numeric("timeout", 300)}
      </div>
    </>}
  </>;
}
