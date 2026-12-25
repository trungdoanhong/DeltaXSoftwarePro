// The remote door opens in one place, after a question: a second caller would open it unasked.
import { describe, expect, it } from "vitest";

const sources = import.meta.glob<string>("/src/**/*.{ts,tsx}", { query: "?raw", import: "default", eager: true });

describe("the remote door", () => {
  it("is turned on only by the dialog that asks", () => {
    const callers = Object.entries(sources)
      .filter(([file, text]) => !file.endsWith(".test.ts") && /\.remoteSetEnabled\((?!false\))/.test(text))
      .map(([file]) => file);
    expect(callers).toEqual(["/src/features/access/DoorConfirm.tsx"]);
  });
});
