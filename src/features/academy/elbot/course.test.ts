import fixtureData from "../../../../fixtures/templates/elbot.json";
import { expect, it } from "vitest";
import { destinations, program, samples } from "./course";

it("keeps Academy examples identical to the scripts exercised against the Rust simulator", async () => {
  const fixture = [7,8,9,10].map(id => ({
    id, source: program(id, "robot0"), vars: samples(id === 8 ? 9 : id), releases: destinations(id),
  }));
  const file = "fixtures/templates/elbot.json";
  if ((globalThis as { process?: { env: Record<string, string> } }).process?.env.UPDATE_FIXTURES) {
    // @ts-expect-error -- Vitest runs in Node, the application has no Node types
    const { writeFileSync } = await import("node:fs");
    writeFileSync(file, JSON.stringify(fixture, null, 2) + "\n");
  } else expect(fixtureData).toEqual(fixture);
});
