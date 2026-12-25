// One set of controls: what `components/` offers is not written a second time elsewhere. A
// second dialog once had no STOP hint, and a second number field dropped a limit when it read
// "12a". OWNER: ui-core.
import { describe, expect, it } from "vitest";

const sources = import.meta.glob("../**/*.{ts,tsx}", { eager: true, query: "?raw", import: "default" }) as Record<string, string>;
const styles = import.meta.glob("../**/*.css", { eager: true, query: "?raw", import: "default" }) as Record<string, string>;

// From here `./X` is the kit; the mock backend stands in for the core and has words of its own.
const isKit = (path: string) => path.startsWith("./");
const outside = Object.entries(sources).filter(([path]) => !isKit(path) && !path.startsWith("../api/mock/") && !/\.test\.tsx?$/.test(path));
const using = (pattern: RegExp, except: string[] = []) =>
  outside.filter(([path, text]) => pattern.test(text) && !except.includes(path)).map(([path]) => path);

describe("the shared controls", () => {
  it("reads the sources", () => {
    expect(outside.length).toBeGreaterThan(150);
    expect(Object.keys(styles).length).toBeGreaterThan(10);
  });

  it("has nothing of the same name elsewhere", () => {
    const exported = new Set<string>();
    for (const [path, text] of Object.entries(sources)) {
      if (!isKit(path) || path.endsWith(".test.ts")) continue;
      for (const [, name] of text.matchAll(/^export (?:function|const) (\w+)/gm)) exported.add(name);
    }
    expect(exported.size).toBeGreaterThan(30);
    const doubles: string[] = [];
    for (const [path, text] of outside) {
      for (const [, name] of text.matchAll(/^(?:export )?(?:function|const) (\w+)/gm)) if (exported.has(name)) doubles.push(`${path}: ${name}`);
    }
    expect(doubles).toEqual([]);
  });

  it("opens dialogs and menus in one way, with the STOP hint and the focus kept inside", () => {
    expect(using(/createPortal/, ["../features/touch/OnScreenKeyboard.tsx"])).toEqual([]);
    expect(using(/aria-modal|role="(?:alert)?dialog"|role="menu"/)).toEqual([]);
  });

  it("reads a typed number in one way", () => {
    expect(using(/\.replace\((?:","|\/,\/g?), "\."\)/)).toEqual([]);
  });

  it("uses only colours and sizes that exist", () => {
    const defined = new Set<string>();
    for (const text of Object.values(styles)) for (const [, name] of text.matchAll(/(--[\w-]+)\s*:/g)) defined.add(name);
    // Some are set by a component on its own element.
    for (const text of Object.values(sources)) for (const [, name] of text.matchAll(/["'`](--[\w-]+)["'`]/g)) defined.add(name);
    const missing: string[] = [];
    for (const [path, text] of [...Object.entries(styles), ...outside]) {
      for (const [, name] of text.matchAll(/var\((--[\w-]+)/g)) if (!defined.has(name)) missing.push(`${path}: ${name}`);
    }
    expect(missing).toEqual([]);
  });
});
