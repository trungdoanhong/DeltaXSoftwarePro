// One word for each core notion, in English and in Vietnamese. Use these words in every text;
// `glossary.test.ts` finds the words that were given up, in the app's dictionaries, the pendant,
// the plugins and the GScript reference. OWNER: lead (contract).

export interface Avoid {
  lang: "en" | "vi";
  /** The words given up, separated by "|". Whole words, any case unless `exact`. */
  words: string;
  exact?: boolean;
  /** The Vietnamese word is wrong only where the English text says this. */
  whenEn?: string;
  /** Keys where the word means something else. A key that no longer needs it fails the test. */
  except?: readonly string[];
  /** Plugins (folder names) where the word means something else. */
  exceptPlugins?: readonly string[];
}

export interface Term {
  en: string;
  vi: string;
  note: string;
  avoid: readonly Avoid[];
}

export const GLOSSARY: Record<string, Term> = {
  cell: {
    en: "cell",
    vi: "cell",
    note: "All devices of a project together. A carton station (trạm) is one place in it; a Modbus unit also has a station number.",
    avoid: [
      {
        lang: "vi", words: "trạm|khu máy|khu vực máy",
        except: ["templates.index.site", "templates.index.empty", "templates.index.lost", "templates.index.teach", "device.modbus.unit.hint"],
      },
      { lang: "vi", words: "hệ thống", whenEn: "cell|fault" },
      {
        lang: "en", words: "station|stations",
        except: ["templates.index.site", "templates.index.empty", "templates.index.lost", "templates.index.teach", "device.modbus.unit.hint"],
      },
    ],
  },
  home: {
    en: "Home, home position",
    vi: "Về gốc, vị trí gốc",
    note: "The button and the act: Về gốc. The place: vị trí gốc. Kept in English: Vision Home Recovery (a name) and the PLC signal Home.",
    avoid: [{ lang: "vi", words: "home", except: ["vh.title", "arm.recovery", "line.plc.enable.hint", "line.map.home"] }],
  },
  stop: { en: "STOP", vi: "DỪNG", note: "The one button (Esc) that halts everything. Stopping one program is Dừng.", avoid: [{ lang: "vi", words: "STOP", exact: true }] },
  fault: { en: "fault, reset the fault", vi: "lỗi, xoá lỗi", note: "The state that stops the cell. Sự cố is an incident, not the state.", avoid: [] },
  simulated: { en: "simulated, simulator", vi: "giả lập", note: "A device or cell that is not real.", avoid: [{ lang: "vi", words: "mô phỏng" }] },
  dryRun: { en: "dry run", vi: "chạy thử", note: "A program played on the simulated copy; nothing moves.", avoid: [] },
  job: { en: "Vision job, job", vi: "job Vision, job", note: "What one camera looks for.", avoid: [{ lang: "vi", words: "tác vụ|thị giác" }] },
  part: {
    en: "part",
    vi: "vật",
    note: "What the robot picks, glues or checks. Chi tiết means details. Phôi stays in Hệ toạ độ phôi (work frame), for a raw blank (Pallet) and for welded plates (Weld).",
    avoid: [
      { lang: "vi", words: "linh kiện" },
      { lang: "vi", words: "chi tiết", whenEn: "parts?|pieces?", except: ["vision.image.light.hdr.hint", "vision.kinds.hint"], exceptPlugins: ["pallet"] },
      { lang: "vi", words: "(?<!toạ độ )phôi", except: ["robot3d.weld.legend"], exceptPlugins: ["pallet", "weld"] },
    ],
  },
  place: { en: "place", vi: "ô", note: "One spot of a tray or a carton. Vị trí is a position of the robot.", avoid: [{ lang: "en", words: "pocket|pockets" }] },
  carton: { en: "carton", vi: "thùng", note: "What parts are packed into.", avoid: [{ lang: "vi", words: "hộp", whenEn: "cartons?" }] },
  tool: {
    en: "tool, tool tip",
    vi: "dụng cụ, đầu dụng cụ",
    note: "What the robot carries, and its tip (TCP). Công cụ is a tool of the software.",
    avoid: [
      { lang: "vi", words: "đầu công tác|đầu công cụ" },
      {
        lang: "vi", words: "công cụ",
        except: ["ac.12.goal", "plugins.lead", "ai.tools.none", "ai.tools.readOnly.hint", "ai.tools.control.allowed", "ai.tools.control.blocked"],
        exceptPlugins: ["weld"],
      },
    ],
  },
  gripper: { en: "gripper", vi: "tay kẹp", note: "A suction cup is giác hút.", avoid: [{ lang: "vi", words: "tay gắp|đầu gắp|đầu kẹp" }] },
  io: { en: "output, input", vi: "ngõ ra, ngõ vào", note: "Signals. Đầu ra with a capital is the last step of a Vision job.", avoid: [{ lang: "vi", words: "đầu ra|đầu vào", exact: true }] },
  keepOut: { en: "keep-out box", vi: "vùng cấm", note: "A box the simulated robot must not touch.", avoid: [{ lang: "vi", words: "hộp vật cản" }] },
  project: { en: "project", vi: "dự án", note: "", avoid: [{ lang: "vi", words: "project|projects" }] },
  panel: { en: "panel", vi: "bảng", note: "The Workspace panel is Vùng làm việc.", avoid: [{ lang: "vi", words: "panel|panels" }] },
};

/** The tone mark goes on the second vowel of oa, oe and uy at the end of a syllable: xoá, toạ, tuỳ. */
export const OLD_ACCENTS = /(?:[òóỏõọ][ae]|[ùúủũụ]y)(?!\p{L})/iu;

const ALL: readonly Avoid[] = Object.values(GLOSSARY).flatMap((term) => term.avoid);

/** The words given up that a text uses, ignoring `{placeholders}`. */
export function givenUp(lang: "en" | "vi", text: string, english: string, key = "", plugin = "", avoids: readonly Avoid[] = ALL): string[] {
  const plain = text.replace(/\{\w+\}/g, "{}");
  const word = (list: string, exact?: boolean) => new RegExp(`(?<![\\p{L}\\p{N}_])(?:${list})(?![\\p{L}\\p{N}_])`, exact ? "u" : "iu");
  const found: string[] = [];
  const old = lang === "vi" && avoids === ALL ? OLD_ACCENTS.exec(plain) : null;
  if (old) found.push(old[0]);
  for (const a of avoids) {
    if (a.lang !== lang || a.except?.includes(key) || a.exceptPlugins?.includes(plugin)) continue;
    if (a.whenEn && !word(a.whenEn).test(english)) continue;
    const m = word(a.words, a.exact).exec(plain);
    if (m) found.push(m[0]);
  }
  return found;
}
