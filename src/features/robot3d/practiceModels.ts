// The project's practice parts from 3D files, read for the 3D view: what the simulated robots
// take and what rides the belts is drawn as its model. OWNER: ui-robot3d.
import { useEffect, useState } from "react";
import type * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { api } from "../../api";
import { useApp } from "../../store/app";
import { modelTemplate } from "./cellEquipment";

/** Read models, by part id and the size it had: a part changes only when it is added again. */
const read = new Map<string, Promise<THREE.Object3D | null>>();

function model(id: string, key: string): Promise<THREE.Object3D | null> {
  let found = read.get(key);
  if (!found) {
    found = api
      .visionPracticePartFile(id)
      .then(async (base64) => {
        const bytes = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
        const gltf = await new GLTFLoader().parseAsync(bytes.buffer, "");
        return modelTemplate(gltf.scene);
      })
      .catch(() => null);
    read.set(key, found);
  }
  return found;
}

/** The practice parts' models by lower-case name, while `on`. */
export function usePracticeModels(on: boolean): ReadonlyMap<string, THREE.Object3D> {
  const project = useApp((s) => s.project?.path ?? null);
  const parts = useApp((s) => s.vision?.practiceParts);
  const [models, setModels] = useState<ReadonlyMap<string, THREE.Object3D>>(() => new Map());
  useEffect(() => {
    if (!on || !project) return;
    let alive = true;
    const usable = (parts ?? []).filter((p) => !p.problem);
    void Promise.all(usable.map((p) => model(p.id, `${project}:${p.id}:${p.size.join(",")}:${p.triangles}`))).then((loaded) => {
      if (!alive) return;
      const next = new Map<string, THREE.Object3D>();
      usable.forEach((p, i) => {
        const m = loaded[i];
        if (m) next.set(p.name.trim().toLowerCase(), m);
      });
      setModels(next);
    });
    return () => {
      alive = false;
    };
  }, [on, project, parts]);
  return models;
}
