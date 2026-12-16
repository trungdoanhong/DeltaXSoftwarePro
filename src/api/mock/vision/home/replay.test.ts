import { expect, it } from "vitest";
import { devicesMock } from "../../devices";
import { homeMock, replay } from "./index";

it("replays the selected simulated grid and never substitutes a different measurement", async () => {
  const normal = await replay("example", { base: 60, wrist: 31 });
  const small = { base: 23, wrist: 23 };
  const current = await replay("example", small);
  expect(current.jpeg).not.toBe(normal.jpeg);
  expect(current.boards[0]).not.toEqual(normal.boards[0]);
  expect(current.boards.map((b) => b.length)).toEqual([49, 49]);
  expect(current.candidates).toHaveLength(4);
  expect((await replay("live", small)).quality).toBe("singular");
  expect((await replay("obscured", small)).quality).toBe("poorView");
  await expect(replay("example", { ...small, base: 22 })).rejects.toMatchObject({ code: "unsupported" });
});

it("checks the simulated Elbot, mount and paper before acknowledging a mock export", async () => {
  const { config: { id } } = await devicesMock.startDemo("elbot");
  const request = { board: "base", paper: "A4", format: "pdf", squares: { base: 23, wrist: 31 } } as const;
  const invalid = { code: "invalidArgument" };
  try {
    await expect(homeMock.exportHomeBoard(id, request, "/mock/a.pdf")).resolves.toBeUndefined();
    await expect(homeMock.exportHomeBoard(id, { ...request, squares: { base: 24, wrist: 31 } }, "/mock/a.pdf"))
      .rejects.toMatchObject(invalid);
    await expect(homeMock.visionHome(id, "example", { base: 23, wrist: 32 })).rejects.toMatchObject(invalid);
  } finally {
    await devicesMock.disconnectDevice(id);
    await devicesMock.removeDevice(id);
  }
  await expect(homeMock.exportHomeBoard(id, request, "/mock/a.pdf")).rejects.toMatchObject(invalid);
});

it("uses the same phone sheet dimensions as the desktop exporter", async () => {
  const { phoneMock } = await import("../../phone");
  const svg = await phoneMock.phoneSheetSvg(24);
  expect(svg).toContain('width="212mm" height="224mm"');
});
