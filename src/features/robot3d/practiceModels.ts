// The project's practice parts from 3D files, read for the 3D view: what the simulated robots
// take and what rides the belts is drawn as its model. OWNER: ui-robot3d.
import { useEffect, useState } from "react";
import type * as THREE from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { api } from "../../api";
import { useApp } from "../../store/app";
import { modelTemplate } from "./cellEquipment";

/** How often the project's parts are asked again while the view is open, ms. */
const EVERY_MS = 10_000;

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
  const [models, setModels] = useState<ReadonlyMap<string, THREE.Object3D>>(() => new Map());
  useEffect(() => {
    if (!on || !project) return;
    let alive = true;
    let shown = "";
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = async () => {
      try {
        const parts = ((await api.visionState()).practiceParts ?? []).filter((p) => !p.problem);
        const key = parts.map((p) => `${p.id}:${p.size.join(",")}:${p.triangles}`).join("|");
        if (key !== shown) {
          const loaded = await Promise.all(parts.map((p) => model(p.id, `${project}:${p.id}:${p.size.join(",")}:${p.triangles}`)));
          if (!alive) return;
          const next = new Map<string, THREE.Object3D>();
          parts.forEach((p, i) => {
            const m = loaded[i];
            if (m) next.set(p.name.trim().toLowerCase(), m);
          });
          shown = key;
          setModels(next);
        }
      } catch {
        // No vision in this app, or a passing error: asked again later.
      }
      if (alive) timer = setTimeout(() => void ask(), EVERY_MS);
    };
    void ask();
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [on, project]);
  return models;
}
