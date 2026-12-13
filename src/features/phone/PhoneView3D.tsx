// The phone in 3D over the printed Delta X sheet (roadmap stage 39): where it is and where
// it looks, its zero as a ghost, the move from the zero as an arrow, and the path it took.
// Drawn on demand from the phone's store. Loaded on demand (three.js). OWNER: ui-phone.
import { IconFocusCentered } from "@tabler/icons-react";
import { useEffect, useRef } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { themeColour } from "../robot3d/theme";
import type { M3, V3 } from "./motion";
import { usePhone } from "./phoneLink";

const PHONE = { w: 75, h: 155, d: 8, below: 62 };

/** The phone's place: camera axes (rows of `r`) as columns, the camera's centre as origin. */
function poseMatrix(r: M3, p: V3): THREE.Matrix4 {
  return new THREE.Matrix4().set(
    r[0][0], r[1][0], r[2][0], p[0],
    r[0][1], r[1][1], r[2][1], p[1],
    r[0][2], r[1][2], r[2][2], p[2],
    0, 0, 0, 1,
  );
}

/** A phone in its camera's frame (x right, y down, z where the camera looks). */
function phoneModel(body: THREE.Material, screen: THREE.Material, lens: THREE.Material, ray: THREE.Material | null) {
  const g = new THREE.Group();
  const box = new THREE.Mesh(new THREE.BoxGeometry(PHONE.w, PHONE.h, PHONE.d), body);
  box.position.set(0, PHONE.below - PHONE.h / 2 + 12, -PHONE.d / 2);
  g.add(box);
  const glass = new THREE.Mesh(new THREE.PlaneGeometry(PHONE.w - 6, PHONE.h - 8), screen);
  glass.position.set(0, box.position.y, -PHONE.d - 0.3);
  glass.rotation.y = Math.PI;
  g.add(glass);
  const eye = new THREE.Mesh(new THREE.CylinderGeometry(5, 5, 2, 20), lens);
  eye.rotation.x = Math.PI / 2;
  eye.position.set(0, 0, 0.6);
  g.add(eye);
  if (ray) {
    const line = new THREE.Line(new THREE.BufferGeometry().setFromPoints([new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, 0, 220)]), ray);
    line.computeLineDistances();
    g.add(line);
  }
  g.matrixAutoUpdate = false;
  return g;
}

function sheetTexture(): THREE.CanvasTexture {
  const n = 8;
  const px = 64;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = n * px;
  const c = canvas.getContext("2d")!;
  c.fillStyle = "#fff";
  c.fillRect(0, 0, n * px, n * px);
  for (let row = 0; row < n; row++)
    for (let col = 0; col < n; col++) {
      if ((col + row) % 2 === 1) {
        c.fillStyle = "#111";
        c.fillRect(col * px, row * px, px, px);
      } else {
        // The marker inside a white square, drawn as a plain dot pattern.
        c.fillStyle = "#333";
        const m = px * 0.25;
        c.fillRect(col * px + m, row * px + m, px - 2 * m, px - 2 * m);
        c.fillStyle = "#fff";
        c.fillRect(col * px + m * 1.5, row * px + m * 1.5, (px - 2 * m) / 2, (px - 2 * m) / 2);
      }
    }
  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  texture.anisotropy = 4;
  return texture;
}

export default function PhoneView3D({ fitLabel }: { fitLabel: string }) {
  const host = useRef<HTMLDivElement>(null);
  const fitRef = useRef<() => void>(() => {});

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    el.appendChild(renderer.domElement);
    const scene = new THREE.Scene();
    scene.add(new THREE.HemisphereLight(0xffffff, 0x888888, 2.4));
    const sun = new THREE.DirectionalLight(0xffffff, 1.4);
    sun.position.set(-200, 600, 300);
    scene.add(sun);

    // The sheet's frame: X right, Y up the sheet, Z out of the paper (three.js has Y up).
    const world = new THREE.Group();
    world.rotation.x = -Math.PI / 2;
    scene.add(world);

    const accent = themeColour(el, "--accent", "#2563eb").colour;
    const faint = themeColour(el, "--border-strong", "#9aa0aa").colour;
    const text2 = themeColour(el, "--text-2", "#5b616e").colour;

    const grid = new THREE.GridHelper(1000, 20, faint, faint);
    (grid.material as THREE.Material).transparent = true;
    (grid.material as THREE.Material).opacity = 0.35;
    scene.add(grid);

    const texture = sheetTexture();
    const paperMat = new THREE.MeshStandardMaterial({ color: 0xffffff, roughness: 0.9 });
    const sheetMat = new THREE.MeshStandardMaterial({ map: texture, roughness: 0.85 });
    const paper = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), paperMat);
    const sheet = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), sheetMat);
    world.add(paper, sheet);
    const axes = new THREE.Group();
    world.add(axes);

    const bodyMat = new THREE.MeshStandardMaterial({ color: accent, roughness: 0.45, metalness: 0.1 });
    const screenMat = new THREE.MeshStandardMaterial({ color: 0x111418, roughness: 0.3 });
    const lensMat = new THREE.MeshStandardMaterial({ color: 0x222222, roughness: 0.2 });
    const rayMat = new THREE.LineDashedMaterial({ color: accent, dashSize: 8, gapSize: 6 });
    const phone = phoneModel(bodyMat, screenMat, lensMat, rayMat);
    world.add(phone);
    const ghostMat = new THREE.MeshStandardMaterial({ color: text2, transparent: true, opacity: 0.22, depthWrite: false });
    const ghost = phoneModel(ghostMat, ghostMat, ghostMat, null);
    world.add(ghost);

    const arrow = new THREE.ArrowHelper(new THREE.Vector3(1, 0, 0), new THREE.Vector3(), 1, 0xf59e0b, 10, 6);
    world.add(arrow);
    const trailGeo = new THREE.BufferGeometry();
    trailGeo.setAttribute("position", new THREE.BufferAttribute(new Float32Array(400 * 3), 3));
    const trail = new THREE.Line(trailGeo, new THREE.LineBasicMaterial({ color: accent, transparent: true, opacity: 0.55 }));
    trail.frustumCulled = false;
    world.add(trail);

    const camera = new THREE.PerspectiveCamera(40, 1, 5, 10000);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = false;

    let side = 0;
    const fit = () => {
      const st = usePhone.getState();
      if (st.source === "ar" && st.zero) {
        // In AR there is no sheet: the phone's zero in the middle, seen from the front.
        const [x, y, z] = st.zero.position;
        controls.target.set(x, z, -y);
        camera.position.set(x + 380, z + 420, -y + 820);
        controls.update();
        render();
        return;
      }
      const s = side || 192;
      // From the front and a little above, the sheet's centre in the middle.
      // The phone is usually 200 to 400 mm above the sheet: keep both in view.
      controls.target.set(s / 2, 140, -s / 2);
      camera.position.set(s / 2 + 380, 560, -s / 2 + 820);
      controls.update();
      render();
    };
    fitRef.current = fit;

    const placeSheet = (square: number) => {
      const s = square * 8;
      if (s === side) return;
      const first = side === 0;
      side = s;
      const margin = square * 0.5;
      paper.scale.set(s + 2 * margin, s + 2 * margin, 1);
      paper.position.set(s / 2, s / 2, -0.4);
      sheet.scale.set(s, s, 1);
      sheet.position.set(s / 2, s / 2, 0);
      axes.clear();
      const len = Math.max(40, s * 0.3);
      for (const [dir, colour] of [
        [new THREE.Vector3(1, 0, 0), 0xef4444],
        [new THREE.Vector3(0, 1, 0), 0x22c55e],
        [new THREE.Vector3(0, 0, 1), 0x3b82f6],
      ] as const)
        axes.add(new THREE.ArrowHelper(dir, new THREE.Vector3(0, 0, 0.5), len, colour, len * 0.16, len * 0.09));
      grid.position.set(s / 2, -0.8, -s / 2);
      if (first) fit();
    };

    let frame = 0;
    function render() {
      if (frame) return;
      frame = requestAnimationFrame(() => {
        frame = 0;
        renderer.render(scene, camera);
      });
    }

    let fittedAr = false;
    const update = (s = usePhone.getState()) => {
      placeSheet(s.squareMm);
      // In AR (no sheet): no sheet drawn, the floor grid 300 mm below the zero, the view
      // fitted once on the zero.
      const ar = s.source === "ar";
      sheet.visible = paper.visible = !ar;
      if (ar && s.zero) grid.position.y = s.zero.position[2] - 300;
      else if (!ar) grid.position.y = -0.8;
      if (ar && s.zero && !fittedAr) {
        fittedAr = true;
        fit();
      }
      if (!ar) fittedAr = false;
      const p = s.pose;
      const seen = !!(p?.found && p.position && p.rotation);
      phone.visible = seen || s.trail.length > 0;
      if (seen) phone.matrix.copy(poseMatrix(p!.rotation!, p!.position!));
      bodyMat.color.copy(s.tracking ? accent : text2);
      phone.matrixWorldNeedsUpdate = true;
      ghost.visible = !!s.zero && phone.visible;
      if (s.zero) {
        ghost.matrix.copy(poseMatrix(s.zero.rotation, s.zero.position));
        ghost.matrixWorldNeedsUpdate = true;
      }
      const now = seen ? p!.position! : null;
      if (s.zero && now) {
        const d = new THREE.Vector3(now[0] - s.zero.position[0], now[1] - s.zero.position[1], now[2] - s.zero.position[2]);
        const l = d.length();
        arrow.visible = l > 2;
        if (l > 2) {
          arrow.position.set(...s.zero.position);
          arrow.setDirection(d.normalize());
          arrow.setLength(l, Math.min(12, l * 0.3), Math.min(7, l * 0.2));
        }
      } else arrow.visible = false;
      const attr = trailGeo.getAttribute("position") as THREE.BufferAttribute;
      const pts = s.trail.slice(-400);
      pts.forEach((q, i) => attr.setXYZ(i, q[0], q[1], q[2]));
      attr.needsUpdate = true;
      trailGeo.setDrawRange(0, pts.length);
      render();
    };

    const resize = () => {
      const w = Math.max(1, el.clientWidth);
      const h = Math.max(1, el.clientHeight);
      renderer.setSize(w, h);
      camera.aspect = w / h;
      camera.updateProjectionMatrix();
      render();
    };
    const observer = new ResizeObserver(resize);
    observer.observe(el);
    resize();
    update();
    controls.addEventListener("change", render);
    const unsubscribe = usePhone.subscribe((s) => update(s));

    return () => {
      unsubscribe();
      observer.disconnect();
      if (frame) cancelAnimationFrame(frame);
      controls.dispose();
      texture.dispose();
      scene.traverse((o) => {
        const mesh = o as THREE.Mesh;
        mesh.geometry?.dispose?.();
      });
      for (const m of [paperMat, sheetMat, bodyMat, screenMat, lensMat, rayMat, ghostMat]) m.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    };
  }, []);

  return (
    <div className="phone-3d" ref={host}>
      <button type="button" className="btn sm icon phone-3d-fit" onClick={() => fitRef.current()} title={fitLabel} aria-label={fitLabel}>
        <IconFocusCentered size={16} aria-hidden />
      </button>
    </div>
  );
}
