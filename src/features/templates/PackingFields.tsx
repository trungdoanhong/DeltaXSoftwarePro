import type { ReactNode } from "react";
import { useT } from "../../i18n";
import { packFields, type Packing } from "./packing";
import "./templates.css";

export function PackingFields({ value, change, children }: {
  value: Packing; change(p: Packing): void; children?: ReactNode;
}) {
  const t = useT();
  return <div className="pack-fields">
    {(Object.keys(packFields) as (keyof Packing)[]).map(k => <label key={k}>{t("pack." + k)}
      <select className="input" value={value[k]} onChange={e => change({ ...value, [k]: +e.target.value })}>
        {packFields[k].map(n => <option key={n} value={n}>{k === "bag" ? n + " × " + n/2 : n}</option>)}
      </select>
    </label>)}
    {children}
  </div>;
}
