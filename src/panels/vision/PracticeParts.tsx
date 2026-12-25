// Practice parts from 3D files (stage 33): which of the project's parts the practice table or
// belt carries, and the dialog that reads a 3D file into one. OWNER: ui-vision.
import { IconCube, IconPhoto, IconTrash, IconUpload } from "@tabler/icons-react";
import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { api } from "../../api";
import type { CameraSettings, PracticeLayout, PracticePart, VisionState } from "../../api/types";
import { useT } from "../../i18n";
import { ui } from "../../store/ui";
import { Dialog } from "../../features/ui/Dialog";
import { NumberField } from "../../components/NumberField";
import { CommitNumber } from "./fields";
import {
  DOWNS,
  loadPart,
  MAX_BYTES,
  MAX_SIZE_MM,
  MAX_TRIANGLES,
  MIN_SIZE_MM,
  PART_FORMATS,
  PART_RESOURCES,
  UNITS,
  guessPose,
  imageOf,
  paint,
  SIMPLE_SHAPES,
  simplePart,
  posed,
  sizeOf,
  sizeProblem,
  toGlb,
  type Down,
  type LoadedPart,
  type PartPose,
  type SimpleShape,
  type Unit,
} from "./partFile";
import { Segmented } from "../../features/ui/controls";

/** The parts as the practice cameras see them from above, by id and size. */
const tops = new Map<string, string>();

function Top({ part }: { part: PracticePart }) {
  const key = `${part.id}:${part.size.join(",")}:${part.triangles}`;
  const [src, setSrc] = useState(tops.get(key) ?? null);
  useEffect(() => {
    if (part.problem || tops.has(key)) return;
    let live = true;
    api
      .visionPracticePartTop(part.id)
      .then((url) => {
        tops.set(key, url);
        if (live) setSrc(url);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [key, part.id, part.problem]);
  return src ? <img className="vis-ppart-top" src={src} alt="" /> : <span className="vis-ppart-top">{<IconCube size={18} />}</span>;
}

interface FieldProps {
  camera: string;
  parts: readonly PracticePart[];
  settings: CameraSettings | undefined;
  change: (patch: Partial<CameraSettings>) => void;
  takeState: (state: VisionState) => void;
}

/** Which of the project's practice parts the practice table or belt carries. */
export function PracticePartsField({ camera, parts, settings, change, takeState }: FieldProps) {
  const t = useT();
  const belt = camera === "sim:belt";
  const layout = settings?.simParts ?? null;
  const [adding, setAdding] = useState(false);
  const [removing, setRemoving] = useState<PracticePart | null>(null);
  const share = (id: string) => layout?.parts.find((p) => p.part === id)?.share ?? 0;
  const setLayout = (next: PracticeLayout | null) => change({ simParts: next && next.parts.length ? next : null });
  const base = (): PracticeLayout => layout ?? { parts: [], spacingMm: 75, turned: true, count: 8 };
  const longest = Math.max(
    0,
    ...(layout?.parts ?? []).map((s) => {
      const p = parts.find((x) => x.id === s.part);
      return p ? (layout?.turned ? Math.hypot(p.size[0], p.size[1]) : p.size[0]) : 0;
    }),
  );
  const toggle = (part: PracticePart, on: boolean) => {
    const now = base();
    const list = on ? [...now.parts, { part: part.id, share: 1 }] : now.parts.filter((p) => p.part !== part.id);
    let spacing = now.spacingMm;
    if (on && belt) {
      // Room for the new part on the belt, as the core asks.
      const along = now.turned ? Math.hypot(part.size[0], part.size[1]) : part.size[0];
      spacing = Math.max(spacing, Math.ceil(Math.max(longest, along) + 5));
    }
    setLayout({ ...now, parts: list, spacingMm: spacing });
  };
  const remove = async (part: PracticePart) => {
    setRemoving(null);
    try {
      takeState(await api.visionRemovePracticePart(part.id));
    } catch (e) {
      ui.toastError(e);
    }
  };

  return (
    <div className="field">
      <span className="label">{t(belt ? "vision.image.parts.belt" : "vision.image.parts.table")}</span>
      <p className="vis-note">{t(layout ? "vision.image.parts.own" : "vision.image.parts.builtIn")}</p>
      {parts.length ? (
        <ul className="vis-list">
          {parts.map((part) => {
            const n = share(part.id);
            return (
              <li key={part.id} className="vis-ppart" data-off={n === 0}>
                <label className="row">
                  <input type="checkbox" checked={n > 0} disabled={Boolean(part.problem)} onChange={(e) => toggle(part, e.target.checked)} />
                  <Top part={part} />
                  <span className="vis-ppart-name">
                    <span>{part.name}</span>
                    <span className="small mono">
                      {part.size.map((v) => Math.round(v * 10) / 10).join(" × ")} mm
                      {part.textured ? ` · ${t("vision.image.parts.textured")}` : ""}
                    </span>
                  </span>
                </label>
                {n > 0 && layout && layout.parts.length > 1 ? (
                  <CommitNumber
                    value={n}
                    min={1}
                    max={20}
                    width="64px"
                    unit="×"
                    label={t("vision.image.parts.share")}
                    onCommit={(v) =>
                      v !== null && setLayout({ ...layout, parts: layout.parts.map((p) => (p.part === part.id ? { ...p, share: v } : p)) })
                    }
                  />
                ) : null}
                <button type="button" className="btn icon" title={t("vision.image.parts.remove")} aria-label={t("vision.image.parts.remove")} onClick={() => setRemoving(part)}>
                  <IconTrash size={15} />
                </button>
                {part.problem ? <p className="vis-note warn">{part.problem}</p> : null}
              </li>
            );
          })}
        </ul>
      ) : null}
      {belt ? (
        <>
          <span className="row">
            <span className="small">{t("vision.image.parts.speed")}</span>
            <CommitNumber
              value={settings?.simSpeed ?? 30}
              min={5}
              max={300}
              unit="mm/s"
              width="100px"
              label={t("vision.image.parts.speed")}
              onCommit={(v) => v !== null && change({ simSpeed: v === 30 ? null : v })}
            />
          </span>
          <p className="vis-note">{t("vision.image.parts.speed.note")}</p>
        </>
      ) : null}
      {layout ? (
        <div className="row vis-wrap">
          {belt ? (
            <span className="row">
              <span className="small">{t("vision.image.parts.spacing")}</span>
              <CommitNumber
                value={layout.spacingMm}
                min={Math.max(10, Math.ceil(longest + 5))}
                max={2000}
                unit="mm"
                width="90px"
                label={t("vision.image.parts.spacing")}
                onCommit={(v) => v !== null && setLayout({ ...layout, spacingMm: v })}
              />
            </span>
          ) : (
            <span className="row">
              <span className="small">{t("vision.image.parts.count")}</span>
              <CommitNumber
                value={layout.count}
                min={1}
                max={40}
                width="70px"
                label={t("vision.image.parts.count")}
                onCommit={(v) => v !== null && setLayout({ ...layout, count: Math.round(v) })}
              />
              <span className="small">{t("vision.image.parts.count.note")}</span>
            </span>
          )}
          <label className="row">
            <input
              type="checkbox"
              checked={layout.turned}
              onChange={(e) => {
                const turned = e.target.checked;
                const along = Math.max(
                  0,
                  ...layout.parts.map((s) => {
                    const p = parts.find((x) => x.id === s.part);
                    return p ? (turned ? Math.hypot(p.size[0], p.size[1]) : p.size[0]) : 0;
                  }),
                );
                setLayout({ ...layout, turned, spacingMm: belt ? Math.max(layout.spacingMm, Math.ceil(along + 5)) : layout.spacingMm });
              }}
            />
            <span>{t("vision.image.parts.turned")}</span>
          </label>
        </div>
      ) : null}
      <div className="row">
        <button type="button" className="btn sm" onClick={() => setAdding(true)}>
          <IconUpload size={15} /> {t("vision.image.parts.add")}
        </button>
      </div>
      {adding ? (
        <PartUploadDialog
          taken={parts.map((p) => p.name)}
          onClose={() => setAdding(false)}
          onAdded={(state) => {
            setAdding(false);
            takeState(state);
          }}
        />
      ) : null}
      <Dialog
        open={removing !== null}
        title={t("vision.image.parts.remove")}
        onClose={() => setRemoving(null)}
        strict
        footer={
          <>
            <button type="button" className="btn" onClick={() => setRemoving(null)}>
              {t("common.cancel")}
            </button>
            <button type="button" className="btn danger" onClick={() => removing && void remove(removing)}>
              {t("common.remove")}
            </button>
          </>
        }
      >
        <p>{t("vision.image.parts.remove.confirm", { name: removing?.name ?? "" })}</p>
      </Dialog>
    </div>
  );
}

interface DialogProps {
  /** Names the project's parts already have. */
  taken: string[];
  onClose: () => void;
  onAdded: (state: VisionState) => void;
}

/** Read a 3D file, show it lying on the table, and add it to the project. */
export function PartUploadDialog({ taken, onClose, onAdded }: DialogProps) {
  const t = useT();
  const input = useRef<HTMLInputElement>(null);
  const [part, setPart] = useState<LoadedPart | null>(null);
  const [pose, setPose] = useState<PartPose>({ unit: "mm", down: "-y", quarter: false });
  const [name, setName] = useState("");
  const [color, setColor] = useState("#9aa4b2");
  const [reading, setReading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [root, setRoot] = useState<THREE.Group | null>(null);
  // A part made here instead of read from a file: its shape, sizes (mm) and top photo.
  const [mode, setMode] = useState<"file" | "shape">("file");
  const [shape, setShape] = useState<SimpleShape>("box");
  const [sizes, setSizes] = useState<{ length: number | null; width: number | null; height: number | null }>({ length: 40, width: 30, height: 10 });
  const [photo, setPhoto] = useState<{ name: string; image: HTMLImageElement } | null>(null);
  const photoInput = useRef<HTMLInputElement>(null);

  const toMode = (next: "file" | "shape") => {
    if (next === mode) return;
    setMode(next);
    setPart(null);
    setProblem(null);
    setName("");
    if (next === "shape") setColor("#d97706");
  };

  // A shape is made again whenever its sizes or its photo change (not its colour: the
  // preview paints that).
  useEffect(() => {
    if (mode !== "shape") return;
    const { length, width, height } = sizes;
    if (!length || !height || (shape === "box" && !width) || length <= 0 || height <= 0 || (shape === "box" && width! <= 0)) return setPart(null);
    setPart(simplePart({ shape, length, width: shape === "box" ? width! : length, height, color, photo: photo?.image ?? null }, ""));
    setPose({ unit: "mm", down: "-y", quarter: false });
    setName((n) => n || t(`vision.parts.shape.${shape}`));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode, shape, sizes, photo]);

  const choosePhoto = async (file: File | undefined) => {
    if (!file) return;
    try {
      setPhoto({ name: file.name, image: await imageOf(file) });
      setProblem(null);
    } catch {
      setProblem(t("vision.parts.shape.photo.bad"));
    }
  };

  // The part posed again when the unit or the down side changes.
  useEffect(() => {
    if (!part) return setRoot(null);
    setRoot(posed(part, pose));
  }, [part, pose]);

  const choose = async (files: File[]) => {
    if (!files.length) return;
    setProblem(null);
    setReading(true);
    try {
      const read = await loadPart(files);
      const raw = new THREE.Box3().setFromObject(read.object, true).getSize(new THREE.Vector3());
      setPose(guessPose(read.format, raw));
      setColor(read.color);
      setName((n) => n || read.name);
      setPart(read);
    } catch (e) {
      const message = e instanceof Error ? e.message : String(e);
      setPart(null);
      setProblem(
        message === "no-model"
          ? t("vision.parts.upload.noModel")
          : message === "no-triangles"
            ? t("vision.parts.upload.noTriangles")
            : t("vision.parts.upload.unreadable", { reason: message.replace(/^unreadable: /, "") }),
      );
    } finally {
      setReading(false);
    }
  };

  const size = root ? sizeOf(root) : null;
  const badSize = size ? sizeProblem(size) : null;
  const tooMany = part ? part.triangles > MAX_TRIANGLES : false;
  const cleanName = name.trim();
  const nameTaken = taken.some((n) => n.toLowerCase() === cleanName.toLowerCase());
  const ready = Boolean(part && root && !badSize && !tooMany && cleanName && !nameTaken && cleanName.length <= 60);
  const made = part?.format === "shape";

  const add = async () => {
    if (!part || !root || !ready) return;
    setBusy(true);
    setProblem(null);
    try {
      if (!part.textured || part.format === "shape") paint(part, color);
      const glb = await toGlb(root);
      if (glb.bytes > MAX_BYTES) {
        setProblem(t("vision.parts.upload.tooBig", { mb: (glb.bytes / 1024 / 1024).toFixed(1) }));
        return;
      }
      onAdded(await api.visionAddPracticePart(cleanName, glb.base64));
    } catch (e) {
      ui.toastError(e);
    } finally {
      setBusy(false);
    }
  };

  const accept = [...PART_FORMATS, ...PART_RESOURCES].map((e) => `.${e}`).join(",");
  return (
    <Dialog
      open
      title={t("vision.parts.upload.title")}
      onClose={onClose}
      busy={busy}
      strict
      width={620}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose} disabled={busy}>
            {t("common.cancel")}
          </button>
          <button type="button" className="btn primary" onClick={() => void add()} disabled={!ready || busy}>
            {busy ? t("vision.parts.upload.adding") : t("vision.parts.upload.add")}
          </button>
        </>
      }
    >
      <div className="vis-upload">
        <Segmented
          label={t("vision.parts.mode")}
          value={mode}
          onChange={toMode}
          options={[
            { value: "file", label: t("vision.parts.mode.file") },
            { value: "shape", label: t("vision.parts.mode.shape") },
          ]}
        />
        <p className="vis-note">{t(mode === "file" ? "vision.parts.upload.lead" : "vision.parts.shape.lead")}</p>
        {mode === "shape" ? (
          <div className="row vis-wrap">
            <label className="field">
              <span className="label">{t("vision.parts.shape.kind")}</span>
              <select className="select" value={shape} onChange={(e) => setShape(e.target.value as SimpleShape)}>
                {SIMPLE_SHAPES.map((k) => (
                  <option key={k} value={k}>
                    {t(`vision.parts.shape.${k}`)}
                  </option>
                ))}
              </select>
            </label>
            {(shape === "box" ? (["length", "width", "height"] as const) : (["length", "height"] as const)).map((key) => (
              <label key={key} className="field">
                <span className="label">{t(shape === "cylinder" && key === "length" ? "vision.parts.shape.diameter" : `vision.parts.shape.${key}`)}</span>
                <NumberField
                  value={sizes[key]}
                  onChange={(v) => setSizes((now) => ({ ...now, [key]: v }))}
                  min={MIN_SIZE_MM}
                  max={MAX_SIZE_MM}
                  unit="mm"
                  width="96px"
                  label={t(shape === "cylinder" && key === "length" ? "vision.parts.shape.diameter" : `vision.parts.shape.${key}`)}
                />
              </label>
            ))}
            <div className="field">
              <span className="label">{t("vision.parts.shape.photo")}</span>
              <div className="row">
                <button type="button" className="btn sm" onClick={() => photoInput.current?.click()} disabled={busy}>
                  <IconPhoto size={15} /> {t(photo ? "vision.parts.shape.photo.other" : "vision.parts.shape.photo.choose")}
                </button>
                {photo ? (
                  <>
                    <span className="small mono">{photo.name}</span>
                    <button type="button" className="btn sm ghost" onClick={() => setPhoto(null)} disabled={busy}>
                      {t("common.remove")}
                    </button>
                  </>
                ) : null}
                <input
                  ref={photoInput}
                  type="file"
                  accept=".png,.jpg,.jpeg,.webp,.bmp"
                  hidden
                  onChange={(e) => {
                    const file = e.target.files?.[0];
                    e.target.value = "";
                    void choosePhoto(file);
                  }}
                />
              </div>
              <span className="small">{t("vision.parts.shape.photo.note")}</span>
            </div>
          </div>
        ) : null}
        {mode === "file" ? (
        <div className="row">
          <button type="button" className="btn" onClick={() => input.current?.click()} disabled={reading || busy} data-autofocus>
            <IconUpload size={15} /> {t(part ? "vision.parts.upload.other" : "vision.parts.upload.choose")}
          </button>
          <span className="small">{t("vision.parts.upload.formats")}</span>
          <input
            ref={input}
            type="file"
            multiple
            accept={accept}
            hidden
            onChange={(e) => {
              const files = Array.from(e.target.files ?? []);
              e.target.value = "";
              void choose(files);
            }}
          />
        </div>
        ) : null}
        {reading ? <p className="vis-note">{t("vision.parts.upload.reading")}</p> : null}
        {problem ? <p className="vis-note warn">{problem}</p> : null}
        {part && root ? (
          <>
            <PartPreview root={root} color={part.textured && !made ? null : color} />
            {part.missing.length ? <p className="vis-note warn">{t("vision.parts.upload.missing", { files: part.missing.join(", ") })}</p> : null}
            <dl className="vis-facts">
              <dt>{t("vision.parts.upload.size")}</dt>
              <dd className="mono">{size?.map((v) => v.toFixed(1)).join(" × ")} mm</dd>
              {made ? null : (
                <>
                  <dt>{t("vision.parts.upload.triangles")}</dt>
                  <dd className="mono">{part.triangles.toLocaleString()}</dd>
                  <dt>{t("vision.parts.upload.texture")}</dt>
                  <dd>{t(part.textured ? "common.yes" : "common.no")}</dd>
                </>
              )}
            </dl>
            {badSize ? <p className="vis-note warn">{t(`vision.parts.upload.size.${badSize}`)}</p> : null}
            {tooMany ? <p className="vis-note warn">{t("vision.parts.upload.tooManyTriangles", { n: part.triangles.toLocaleString() })}</p> : null}
            <label className="field">
              <span className="label">{t("vision.parts.upload.name")}</span>
              <input className="input" value={name} maxLength={60} onChange={(e) => setName(e.target.value)} />
            </label>
            {nameTaken ? <p className="vis-note warn">{t("vision.parts.upload.nameTaken")}</p> : null}
            <div className="row vis-wrap">
              {made ? null : (
              <>
              <label className="field">
                <span className="label">{t("vision.parts.upload.unit")}</span>
                <select className="select" value={pose.unit} onChange={(e) => setPose({ ...pose, unit: e.target.value as Unit })}>
                  {UNITS.map((u) => (
                    <option key={u} value={u}>
                      {t(`vision.parts.upload.unit.${u}`)}
                    </option>
                  ))}
                </select>
              </label>
              <label className="field">
                <span className="label">{t("vision.parts.upload.down")}</span>
                <select className="select" value={pose.down} onChange={(e) => setPose({ ...pose, down: e.target.value as Down })}>
                  {DOWNS.map((d) => (
                    <option key={d} value={d}>
                      {t("vision.parts.upload.down.side", { side: d.toUpperCase() })}
                    </option>
                  ))}
                </select>
              </label>
              <label className="row">
                <input type="checkbox" checked={pose.quarter} onChange={(e) => setPose({ ...pose, quarter: e.target.checked })} />
                <span>{t("vision.parts.upload.quarter")}</span>
              </label>
              </>
              )}
              {!part.textured || made ? (
                <label className="field">
                  <span className="label">{t("vision.parts.upload.color")}</span>
                  <input type="color" value={color} onChange={(e) => setColor(e.target.value)} />
                </label>
              ) : null}
            </div>
          </>
        ) : null}
      </div>
    </Dialog>
  );
}

/** The posed part on a 1 cm grid, turned with the mouse. */
function PartPreview({ root, color }: { root: THREE.Group; color: string | null }) {
  const host = useRef<HTMLDivElement>(null);
  const colorRef = useRef(color);
  colorRef.current = color;
  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const width = el.clientWidth || 560;
    const height = 280;
    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    renderer.setSize(width, height);
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    el.appendChild(renderer.domElement);
    const scene = new THREE.Scene();
    scene.add(new THREE.HemisphereLight(0xffffff, 0x777777, 2.2));
    const sun = new THREE.DirectionalLight(0xffffff, 1.6);
    sun.position.set(-0.35, 1, 0.45);
    scene.add(sun);
    const box = new THREE.Box3().setFromObject(root, true);
    const extent = Math.max(0.01, ...box.getSize(new THREE.Vector3()).toArray());
    const cells = Math.max(4, Math.ceil((extent * 1.6) / 0.01));
    const grid = new THREE.GridHelper(cells * 0.01, cells, 0x8899aa, 0xc4ccd6);
    scene.add(grid);
    // The part's direction (its length): an arrow along X.
    scene.add(new THREE.ArrowHelper(new THREE.Vector3(1, 0, 0), new THREE.Vector3(0, 0.0005, 0), extent * 0.8, 0xef4444, extent * 0.08, extent * 0.05));
    scene.add(root);
    const camera = new THREE.PerspectiveCamera(35, width / height, extent / 100, extent * 50);
    camera.position.set(extent * 1.3, extent * 1.1, extent * 1.6);
    const controls = new OrbitControls(camera, renderer.domElement);
    controls.target.set(0, (box.max.y - box.min.y) / 2, 0);
    controls.update();
    let frame = 0;
    const draw = () => {
      frame = requestAnimationFrame(draw);
      const c = colorRef.current;
      if (c)
        root.traverse((o) => {
          const mesh = o as THREE.Mesh;
          if (mesh.isMesh)
            for (const m of [mesh.material].flat() as THREE.MeshStandardMaterial[])
              if (!m.map && `#${m.color.getHexString()}` !== c) {
                m.color.set(c);
                m.vertexColors = false;
                m.needsUpdate = true;
              }
        });
      renderer.render(scene, camera);
    };
    draw();
    return () => {
      cancelAnimationFrame(frame);
      controls.dispose();
      scene.remove(root);
      grid.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    };
  }, [root]);
  return <div ref={host} className="vis-upload-view" />;
}
