// Which device gets a line of a program: the core's rule (`Routing` in
// crates/deltax-gscript/src/runtime/interp.rs), for the browser preview and for the reason shown
// next to Run. Both sides play fixtures/gscript/routes.json. OWNER: ui-program.

/** The device word a line may start with: `robot0 G28`, `io0 Done=1`. */
export const DEVICE_WORD = /^(robot|conveyor|encoder|slider|device|io)\d+$/i;

const FAMILY: Record<string, "conveyor" | "slider" | "encoder"> = {
  M310: "conveyor", M311: "conveyor", M312: "conveyor", M313: "conveyor", M314: "conveyor", M315: "conveyor",
  M320: "slider", M321: "slider", M322: "slider", M323: "slider",
  M316: "encoder", M317: "encoder", M318: "encoder", M319: "encoder", M422: "encoder",
};

export class Routing {
  private family = { conveyor: "conveyor0", slider: "slider0", encoder: "encoder0" };
  private active: string | null = null;

  /** `device`: the one the run was started on. */
  constructor(device?: string | null) {
    if (device?.trim()) this.select(device.trim());
    this.active = null;
  }

  /** `SELECT robot1`, or a line that starts with `robot1`: the lines after it go there too. */
  select(device: string) {
    const word = device.trim().toLowerCase();
    // Writing a signal of a PLC never makes it the target of the G-code after it.
    if (/^io\d+$/.test(word)) return;
    for (const kind of ["conveyor", "encoder", "slider"] as const) if (word.includes(kind)) this.family[kind] = word;
    this.active = word || null;
  }

  /** Where a line without a device word goes; null: to the device of the run. */
  route(line: string): string | null {
    const family = FAMILY[line.trim().split(/\s+/, 1)[0].toUpperCase()];
    return family ? this.family[family] : this.active;
  }
}
