import { expect, it, vi } from "vitest";
import { Design } from "./design";
import { sample, type Job } from "./model";

it("opens an old job, edits and undoes without changing saved data or losing history", async () => {
  const saved = sample();
  const writes: Job[] = [];
  const storage = {save: async (data:unknown)=>{writes.push(data as Job);}};
  const d = new Design(saved,storage);
  const original = structuredClone(d.job);
  expect(d.add({...sample().seams[0],options:{work:7,travel:2}})).toBe(true);
  d.reorder(-1);
  const first = d.save();
  d.reverse();
  expect(d.active.options?.work).toBe(-7);
  d.job.records = [{date:10,ok:true,mm:100,seconds:2,seam:0,runs:1}];
  d.undo();
  expect(d.active.options?.work).toBe(7);
  await Promise.all([first,d.save()]);
  expect(writes[0].records).toBeUndefined();
  expect(new Design(writes[1],storage).job).toEqual(d.job);
  d.undo();
  d.undo();
  expect(d.job).toEqual({...original,records:writes[1].records});
  expect(saved).toEqual(sample());
});

it("never saves a corrupt design and can retry a failed write", async () => {
  const save = vi.fn().mockRejectedValueOnce(new Error("full")).mockResolvedValue(undefined);
  expect(()=>new Design({...sample(),selected:3},{save})).toThrow();
  expect(save).not.toHaveBeenCalled();
  const d = new Design(null,{save});
  await expect(d.save()).rejects.toThrow("full");
  await d.save();
  expect(save).toHaveBeenCalledTimes(2);
});
