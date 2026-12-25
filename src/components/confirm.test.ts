import { describe, expect, it } from "vitest";
import { findProfile } from "../api/mock/devices/profiles";
import { asksFirst, confirmFor } from "./confirm";

describe("lines that ask first", () => {
  const elbot = findProfile("elbot");
  const x3 = findProfile("delta-x-3");

  it("are the dangerous lines of the profile, matched on their first word", () => {
    expect(confirmFor(elbot, "M84")?.reason).toBe("motorsOff");
    expect(confirmFor(elbot, "  m86 ")?.reason).toBe("brakesRelease");
    expect(confirmFor(elbot, "M209")?.reason).toBe("homeReference");
    expect(confirmFor(elbot, "M500")?.reason).toBe("saveSettings");
    expect(confirmFor(elbot, "M502")?.reason).toBe("factoryReset");
    expect(confirmFor(elbot, "M208")?.reason).toBe("driveReset");
    expect(confirmFor(elbot, "M11 P1")?.reason).toBe("outputMode");
    expect(confirmFor(elbot, "M12")).toBeNull();
    expect(confirmFor(elbot, "M85")).toBeNull();
    expect(confirmFor(elbot, "M840")).toBeNull();
    expect(confirmFor(elbot, "")).toBeNull();
  });

  it("are none on a profile that marks none", () => {
    expect(confirmFor(x3, "M84")).toBeNull();
    expect(asksFirst(x3, "motorsOff")).toBe(false);
    expect(asksFirst(elbot, "motorsOff")).toBe(true);
    expect(confirmFor(undefined, "M84")).toBeNull();
  });
});
