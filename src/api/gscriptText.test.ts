import { describe, expect, it } from "vitest";
import { assignedNames, namesIn, own, robotPrefix } from "./gscriptText";

describe("the names of a program the app writes", () => {
  it("get the program's prefix where it writes them, in messages and comments too", () => {
    expect(own("Tray", [
      "#Speed = 100   ; mm/s, #Speed",
      "#At.X = 5",
      'logMessage("#Speed is " + #Speed)',
      "G01 X[#Pick.X] Y[#At.X] F[#Speed]",
      "FOR EACH #Place IN #Box",
      "    G01 X[#Place_current_X]",
      "ENDFOR",
      "IF #Speed == 1 THEN #Slow = 2",
    ].join("\n"))).toBe([
      "#Tray_Speed = 100 ; mm/s, #Tray_Speed",
      "#Tray_At.X = 5",
      'logMessage("#Tray_Speed is " + #Tray_Speed)',
      "G01 X[#Pick.X] Y[#Tray_At.X] F[#Tray_Speed]",
      "FOR EACH #Tray_Place IN #Box",
      "    G01 X[#Tray_Place_current_X]",
      "ENDFOR",
      "IF #Tray_Speed == 1 THEN #Tray_Slow = 2",
    ].join("\n"));
  });

  it("stay as they are where the app or the PLC gives them a meaning", () => {
    const text = 'assert(#Checked == 1 OR #robot0.Simulated == 1, "check")\n#PLC.Out2 = 1\nIF #PLC.In1 == 1 THEN #PLC.Out2 = 0';
    expect(own("Pallet", text)).toBe(text);
  });

  it("stay as they are inside a function, and when asked to keep them", () => {
    const text = "FUNCTION Go(x, y)\n    LOCAL #r = #x\n    G01 X[#r]\nENDFUNCTION\n#Mine = 1\n#Ours = 2";
    expect([...assignedNames(text)]).toEqual(["Mine", "Ours"]);
    expect(own("P", text, ["Mine"])).toBe(text.replace("#Ours", "#P_Ours"));
  });

  it("are not prefixed twice", () => {
    const once = own("Tray", "#Speed = 1\nG01 F[#Speed]");
    expect(own("Tray", once)).toBe(once);
    expect(namesIn(once)).toEqual(new Set(["Tray_Speed"]));
  });

  it("differ between two robots", () => {
    expect(robotPrefix("Draw", "robot0")).toBe("Draw");
    expect(robotPrefix("Draw", "robot2")).toBe("Draw2");
    expect(robotPrefix("Draw", null)).toBe("Draw");
  });
});
