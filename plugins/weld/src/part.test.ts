import { Ray, Vector3 } from "three";
import { describe, expect, it } from "vitest";
import { sample, validJob } from "./model";
import { fitPart, marked, onPart, slabs } from "./part";

const part=fitPart(sample());
const ray=(x:number,y:number)=>new Ray(new Vector3(x,y,900),new Vector3(0,0,-1));

describe("Weld 3D workpiece",()=>{
  it("opens older projects and bounds every stored dimension",()=>{
    expect(validJob(sample())).toBe(true);
    expect(validJob({...sample(),part})).toBe(true);
    expect(part).toMatchObject({x:0,y:650,z:450,width:300,depth:180});
    for (const invalid of [{shape:"mesh"},{width:0},{depth:2001},{x:NaN},{thickness:1.00001}]) {
      expect(validJob({...sample(),part:JSON.parse(JSON.stringify({...part,...invalid}))})).toBe(false);
    }
    expect(slabs({...part,shape:"butt"}).map(s=>s.centre)).toEqual([[0,605,444],[0,695,444]]);
  });

  it("keeps clicks on the visible top surface including the lap step",()=>{
    const lap={...part,shape:"lap" as const};
    expect(onPart(ray(13,670),lap,true)).toEqual([15,670,462]);
    expect(onPart(ray(13,640),lap,false)).toEqual([13,640,450]);
    const side=new Ray(new Vector3(0,680,470),new Vector3(0,-1,-1).normalize());
    expect(onPart(side,lap,false)).toEqual([0,672,462]);
    expect(onPart(ray(151,650),lap,true)).toBeNull();
    expect(onPart(ray(0,741),part,false)).toBeNull();
    expect(onPart(new Ray(new Vector3(0,650,0),new Vector3(0,0,1)),part,false)).toBeNull();
  });

  it("commits complete valid gestures only",()=>{
    const {start:a,end:b}=sample().seams[0];
    expect(marked("line",[a])).toBeNull();
    expect(marked("line",[a,a])).toBeNull();
    expect(marked("line",[a,b])).toMatchObject({start:a,end:b});
    expect(marked("arc",[a,[0,650,450],b])).toBeNull();
    expect(marked("arc",[a,[0,680,450],b])?.via).toEqual([[0,680,450]]);
    expect(marked("curve",[a,[0,680,450],[40,650,450],b])?.via).toHaveLength(2);
    expect(marked("curve",Array.from({length:23},(_,i)=>[i,650,450]))).toBeNull();
  });
});
