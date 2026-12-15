// Canvas, camera and redraw lifetime for one mounted robot model.
// OWNER: ui-robot3d.
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { CSS2DRenderer } from "three/addons/renderers/CSS2DRenderer.js";

/** Coalesce updates. Late notifications from a removed model must not restart its loop. */
export function sceneFrames(tick: FrameRequestCallback) {
  let pending: number | null = null;
  let disposed = false;
  return {
    wake() {
      if (disposed || pending !== null) return;
      pending = requestAnimationFrame((now) => {
        pending = null;
        if (!disposed) tick(now);
      });
    },
    dispose() {
      disposed = true;
      if (pending !== null) cancelAnimationFrame(pending);
      pending = null;
    },
  };
}

export function createSurface(el: HTMLElement, label: string, tick: FrameRequestCallback, reset: () => void, fitHost = false) {
  let renderer: THREE.WebGLRenderer;
  try {
    renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, powerPreference: "low-power" });
  } catch {
    return null;
  }
  renderer.setPixelRatio(Math.min(globalThis.devicePixelRatio || 1, 2));
  renderer.toneMapping = THREE.NeutralToneMapping;
  renderer.domElement.className = "r3d-canvas";
  renderer.domElement.setAttribute("role", "img");
  renderer.domElement.setAttribute("aria-label", label);
  el.prepend(renderer.domElement);

  const labels = new CSS2DRenderer();
  labels.domElement.className = "r3d-labels";
  el.append(labels.domElement);

  const scene = new THREE.Scene();
  const pmrem = new THREE.PMREMGenerator(renderer);
  const room = new RoomEnvironment();
  const environment = pmrem.fromScene(room, 0.04);
  scene.environment = environment.texture;
  scene.environmentIntensity = 0.9;
  const key = new THREE.DirectionalLight(0xffffff, 1.6);
  key.position.set(300, -500, 900);
  scene.add(key);
  const fill = new THREE.HemisphereLight(0xffffff, 0x8a8f99, 0.5);
  fill.position.set(0, 0, 1);
  scene.add(fill);

  const camera = new THREE.PerspectiveCamera(32, 1, 5, 20000);
  camera.up.set(0, 0, 1);
  const controls = new OrbitControls(camera, renderer.domElement);
  controls.enableDamping = true;
  controls.dampingFactor = 0.12;
  controls.zoomSpeed = 0.8;
  controls.minDistance = 150;
  controls.maxDistance = 6000;

  const frames = sceneFrames(tick);
  controls.addEventListener("change", frames.wake);
  renderer.domElement.addEventListener("dblclick", reset);

  const resize = () => {
    const width = Math.max(160, el.clientWidth);
    const height = fitHost ? Math.max(1, el.clientHeight) : Math.round(Math.min(560, Math.max(260, width * 0.95)));
    renderer.setSize(width, height);
    labels.setSize(width, height);
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
    frames.wake();
  };
  const observer = new ResizeObserver(resize);
  observer.observe(el);
  resize();

  return {
    renderer, labels, scene, camera, controls, wake: frames.wake,
    dispose() {
      frames.dispose();
      observer.disconnect();
      controls.removeEventListener("change", frames.wake);
      renderer.domElement.removeEventListener("dblclick", reset);
      controls.dispose();
      environment.dispose();
      pmrem.dispose();
      room.dispose?.();
      renderer.dispose();
      renderer.domElement.remove();
      labels.domElement.remove();
    },
  };
}
