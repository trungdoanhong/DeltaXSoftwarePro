import { describe, expect, it } from "vitest";
import { dicts } from "../../i18n";
import { cameraName, jobLabel, type Translate } from "./names";

const say = (lang: "en" | "vi"): Translate => (key) => dicts[lang][key] ?? key;

describe("practice names", () => {
  it("cameras are named in the user's language, a real camera as it calls itself", () => {
    const belt = { id: "sim:belt", name: "Practice belt" };
    expect(cameraName(belt, say("en"))).toBe("Practice belt");
    expect(cameraName(belt, say("vi"))).toBe("Băng tải tập");
    expect(cameraName({ id: "usb:x", name: "HD Webcam" }, say("vi"))).toBe("HD Webcam");
  });

  it("a practice job keeps the name programs use, with what it means beside it", () => {
    expect(jobLabel("Belt practice", say("en"))).toBe("Belt practice");
    expect(jobLabel("Belt practice", say("vi"))).toBe("Belt practice (Băng tải tập)");
    expect(jobLabel("Bolts", say("vi"))).toBe("Bolts");
  });
});
