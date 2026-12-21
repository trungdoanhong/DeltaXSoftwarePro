import * as THREE from "three";
import { cartonY, packingZ, sensorX } from "../templates/packing";
import type { lineFrame, Run } from "../templates/packingRun";

export interface PackingScene {
  run: Run;
  frame: ReturnType<typeof lineFrame>;
  time: number;
}

export function buildPackingLine({ run }: PackingScene) {
  const { p } = run;
  const root = new THREE.Group();
  const box = (parent: THREE.Group, x: number, y: number, z: number, l: number, w: number, h: number, color: number) => {
    const mesh = new THREE.Mesh(new THREE.BoxGeometry(l, w, h), new THREE.MeshStandardMaterial({ color }));
    parent.add(mesh);
    mesh.position.set(x, y, z);
    return mesh;
  };
  const z = packingZ - 3;
  const stripes = [0, cartonY].map((y, n) => {
    const width = n ? 106 : 126;
    box(root, 0, y, z - 11, 560, width, 20, 0x243748);
    for (const side of [-1, 1]) box(root, 0, y + side * width / 2, z - 7, 562, 5, 18, 0x8597ae);
    return Array.from({ length: 14 }, () => box(root, 0, y, z - .9, 1.6, width - 6, .2, 0x456079));
  });
  for (const x of [-78, 15]) box(root, x, 0, z - .6, 1.4, 119, .4, 0x50c9cf);
  box(root, sensorX, cartonY - 56, z + 7, 10, 10, 26, 0xf58d26);
  const gate = box(root, sensorX, cartonY, z + 9, 1.4, 108, 1.4, 0xf47f38);
  const cartons = Array.from({ length: run.boxes }, () => {
    const tray = new THREE.Group();
    root.add(tray);
    const { length: l, width: w } = p;
    box(tray, -l/2, 0, -.5, l, w, 1, 0xe5bb86);
    for (const y of [-w/2, w/2]) box(tray, -l/2, y, 6, l, 2, 12, 0xc18d58);
    for (const x of [-l, 0]) box(tray, x, 0, 6, 2, w, 12, 0xc18d58);
    const cells = run.slots.map(s => box(tray, s.x - sensorX, s.y - cartonY, .12, p.bag + 3, p.bag/2 + 3, .2, 0x95673b));
    return { tray, cells };
  });
  const bags = Array.from({ length: 10 + run.slots.length * run.boxes }, () => {
    const bag = new THREE.Group();
    root.add(bag);
    const l = p.bag;
    box(bag, 0, 0, -1.5, l, l/2, 2.8, 0x2765d8);
    for (const x of [-.46, .46]) box(bag, l*x, 0, .05, l*.07, l/2, .35, 0x71b8ff);
    const print = box(bag, l*.3, 0, .14, l*.16, l*.26, .4, 0xffffff);
    const second = box(bag, -l*.3, 0, .14, l*.16, l*.26, .4, 0xffffff);
    box(bag, -l*.025, 0, .14, l*.26, l*.08, .4, 0xf6af32);
    return { bag, print, second };
  });
  function update({ frame, time }: PackingScene) {
    stripes.forEach((row, i) => row.forEach((bar, j) => {
      bar.position.x = -280 + j * 40 + (time * (i ? p.outfeed : p.infeed)) % 40;
    }));
    gate.material.color.setHex(p.incident !== "sensor" && frame.cartons.some(c =>
      c.front >= sensorX && c.front <= sensorX + p.length) ? 0x29d68f : 0xf47f38);
    cartons.forEach(({ tray, cells }, i) => {
      const c = frame.cartons[i];
      tray.position.set(c.front, cartonY, z);
      cells.forEach((cell, j) => cell.visible = !c.filled.includes(j));
    });
    const all = [...frame.bags, ...frame.placed, ...(frame.held ? [frame.tip] : [])];
    bags.forEach(({ bag, print, second }, i) => {
      const b = all[i];
      bag.visible = !!b && b.x < 275;
      if (!b) return;
      const first = "id" in b && b.id === 0;
      print.visible = !first || p.incident !== "hidden";
      second.visible = first && p.incident === "double";
      bag.position.set(b.x, b.y, b.z);
      bag.rotation.z = THREE.MathUtils.degToRad(b.w);
    });
  }
  return { group: root, update };
}
