import { describe, expect, it } from "vitest";
import { withGrant } from "../../features/access/model";
import { accessMock } from "./access";

const code = (p: Promise<unknown>) => p.then(() => "answered", (e) => (e as { code: string }).code);

describe("the extra rights of a paired device", () => {
  it("need Jog, and one device at a time has them", async () => {
    const grants = async (id: string) => (await accessMock.remoteStatus()).devices.find((d) => d.id === id)?.grants;
    await accessMock.remoteSetGrants("mock-phone", ["outputs"]);
    expect(await grants("mock-phone")).toEqual([]);
    await accessMock.remoteSetGrants("mock-phone", ["outputs", "jog"]);
    expect(await grants("mock-phone")).toEqual(["jog", "outputs"]);
    expect(await code(accessMock.remoteSetGrants("mock-laptop", ["jog"]))).toBe("conflict");
    expect(await code(accessMock.remoteSetGrants("nobody", []))).toBe("notFound");
    await accessMock.remoteSetGrants("mock-phone", []);
    expect(await code(accessMock.remoteSetGrants("mock-laptop", ["jog"]))).toBe("answered");
    await accessMock.remoteSetGrants("mock-laptop", []);
  });

  it("go with Jog", () => {
    expect(withGrant(["jog"], "teach", true)).toEqual(["jog", "teach"]);
    expect(withGrant(["jog", "teach"], "jog", false)).toEqual([]);
  });
});
