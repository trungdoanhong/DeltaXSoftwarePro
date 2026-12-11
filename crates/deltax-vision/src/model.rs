//! Practice parts from 3D files: a GLB a user uploaded, made of their own product, so that
//! they practise with it before the robot arrives.
//!
//! The file is read once and drawn from straight above into a [`TopView`]: for every spot
//! of the part, its colour (texture, material and vertex colours, under a lamp a little to
//! the side), its height and how far inside its outline it is. Everything else reads that
//! view: the practice cameras paint it like the built-in parts ([`crate::scene::Shape`]),
//! the practice world takes it only where its outline is, at its height.
//!
//! A GLB follows glTF: Y up, metres. A part lies with glTF +Y up; its length runs along glTF
//! +X (the part's direction), and glTF −Z is the part's left (+Y in robot terms). It is
//! measured again here (the middle of its outline at 0, its bottom at Z 0), whatever the
//! file says.
//!
//! Read with `serde_json` and `image` only: what is not supported (compressed meshes,
//! external files) is refused with a sentence that says so.

use base64::Engine as _;
use parking_lot::RwLock;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// The most triangles a practice part may have: a camera draws it in every picture.
pub const MAX_TRIANGLES: usize = 100_000;
/// The largest file, bytes.
pub const MAX_BYTES: usize = 20 * 1024 * 1024;
/// Smallest and largest a part may be (its longest side), mm: outside this the unit was
/// probably wrong.
pub const MIN_SIZE_MM: f64 = 2.0;
pub const MAX_SIZE_MM: f64 = 800.0;
/// Spots along the longer side of the view from above.
const VIEW_SPOTS: f64 = 400.0;
/// The finest spot, mm.
const FINEST_SPOT: f64 = 0.05;
/// Where the lamp is: a little to the left and the back of straight above.
const LAMP: [f64; 3] = [-0.35, 0.45, 1.0];

/// A part read from a 3D file.
#[derive(Debug)]
pub struct PartModel {
    /// Length (along its direction), width and height, mm.
    pub size: [f64; 3],
    /// Triangles drawn.
    pub triangles: usize,
    /// Whether the file had a texture (else its materials' colours are drawn).
    pub textured: bool,
    /// Its colour seen from above, on average.
    pub average: [u8; 3],
    top: TopView,
}

/// The part seen from straight above, on a grid of square spots.
#[derive(Debug)]
struct TopView {
    /// Side of a spot, mm.
    spot: f64,
    cols: usize,
    rows: usize,
    /// Where the grid's first spot begins (part X, Y, mm).
    origin: [f64; 2],
    color: Vec<[u8; 3]>,
    /// Height of the top at each spot, mm; NaN where nothing is.
    height: Vec<f32>,
    /// How far each spot is inside the outline, mm; negative outside.
    inside: Vec<f32>,
}

impl TopView {
    fn index(&self, x: f64, y: f64) -> Option<usize> {
        let c = ((x - self.origin[0]) / self.spot).floor();
        let r = ((y - self.origin[1]) / self.spot).floor();
        if c < 0.0 || r < 0.0 || c >= self.cols as f64 || r >= self.rows as f64 {
            return None;
        }
        Some(r as usize * self.cols + c as usize)
    }
}

impl PartModel {
    /// Read a GLB file. The error says, in a sentence for the user, what is wrong.
    pub fn from_glb(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_BYTES {
            return Err(format!(
                "The file is {:.1} MB; a practice part may be at most {} MB.",
                bytes.len() as f64 / 1_048_576.0,
                MAX_BYTES / 1_048_576
            ));
        }
        let glb = Glb::parse(bytes)?;
        let triangles = glb.triangles()?;
        if triangles.is_empty() {
            return Err("The file has no surface to draw (no triangles).".into());
        }
        if triangles.len() > MAX_TRIANGLES {
            return Err(format!(
                "The part has {} triangles; a practice part may have at most {}. Simplify it in your 3D program first.",
                triangles.len(),
                MAX_TRIANGLES
            ));
        }
        let textured = triangles.iter().any(|t| t.texture.is_some());
        let (size, top) = draw_from_above(&triangles, &glb.textures)?;
        let (mut sum, mut n) = ([0u64; 3], 0u64);
        for (c, d) in top.color.iter().zip(&top.inside) {
            if *d >= 0.0 {
                for k in 0..3 {
                    sum[k] += c[k] as u64;
                }
                n += 1;
            }
        }
        let average = sum.map(|v| (v / n.max(1)) as u8);
        Ok(Self {
            size,
            triangles: triangles.len(),
            textured,
            average,
            top,
        })
    }

    /// How far inside the outline a point is, mm (`along` the part's direction and `across`
    /// it, from its middle); `None` outside.
    pub fn depth(&self, along: f64, across: f64) -> Option<f64> {
        let i = self.top.index(along, across)?;
        let d = self.top.inside[i];
        (d >= 0.0).then_some(d as f64)
    }

    /// What colour the part shows at a point; `None` outside it.
    pub fn look(&self, along: f64, across: f64) -> Option<[u8; 3]> {
        let i = self.top.index(along, across)?;
        (self.top.inside[i] >= 0.0).then(|| self.top.color[i])
    }

    /// How high the part's top is at a point, mm; `None` outside it.
    pub fn height_at(&self, along: f64, across: f64) -> Option<f64> {
        let i = self.top.index(along, across)?;
        let h = self.top.height[i];
        (self.top.inside[i] >= 0.0 && h.is_finite()).then_some(h as f64)
    }

    /// Farthest any of it is from its middle, mm.
    pub fn reach(&self) -> f64 {
        (self.size[0] / 2.0).hypot(self.size[1] / 2.0)
    }

    /// The view from above as a PNG (transparent where nothing is), for a thumbnail.
    pub fn top_png(&self) -> Vec<u8> {
        let (w, h) = (self.top.cols as u32, self.top.rows as u32);
        let mut img = image::RgbaImage::new(w, h);
        for r in 0..self.top.rows {
            for c in 0..self.top.cols {
                let i = r * self.top.cols + c;
                let px = if self.top.inside[i] >= 0.0 {
                    let [cr, cg, cb] = self.top.color[i];
                    image::Rgba([cr, cg, cb, 255])
                } else {
                    image::Rgba([0, 0, 0, 0])
                };
                // Part +Y (its left) is up on the picture.
                img.put_pixel(c as u32, h - 1 - r as u32, px);
            }
        }
        let mut out = std::io::Cursor::new(Vec::new());
        let _ = img.write_to(&mut out, image::ImageFormat::Png);
        out.into_inner()
    }
}

// ───────────── the parts known in this run ─────────────

/// The parts read in this run, by number: a practice part's [`crate::scene::Shape`] names
/// one by its number, so that shapes stay small and copied freely. The same file read again
/// gets the same number.
struct Registry {
    models: Vec<Arc<PartModel>>,
    by_content: HashMap<u64, u32>,
}

fn registry() -> &'static RwLock<Registry> {
    static REGISTRY: OnceLock<RwLock<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        RwLock::new(Registry {
            models: Vec::new(),
            by_content: HashMap::new(),
        })
    })
}

fn content_key(bytes: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    h.finish()
}

/// Read a GLB and keep it: its number, and the part.
pub fn load(bytes: &[u8]) -> Result<(u32, Arc<PartModel>), String> {
    let key = content_key(bytes);
    if let Some(&n) = registry().read().by_content.get(&key) {
        return Ok((n, registry().read().models[n as usize].clone()));
    }
    let model = Arc::new(PartModel::from_glb(bytes)?);
    let mut reg = registry().write();
    if let Some(&n) = reg.by_content.get(&key) {
        return Ok((n, reg.models[n as usize].clone()));
    }
    let n = reg.models.len() as u32;
    reg.models.push(model.clone());
    reg.by_content.insert(key, n);
    Ok((n, model))
}

/// The part with this number.
pub fn get(n: u32) -> Option<Arc<PartModel>> {
    registry().read().models.get(n as usize).cloned()
}

/// A name kept for the whole run: practice parts carry their kind as `&'static str`. Each
/// different name is kept once.
pub fn kept_name(name: &str) -> &'static str {
    static NAMES: OnceLock<RwLock<std::collections::HashSet<&'static str>>> = OnceLock::new();
    let names = NAMES.get_or_init(Default::default);
    if let Some(&n) = names.read().get(name) {
        return n;
    }
    let mut names = names.write();
    if let Some(&n) = names.get(name) {
        return n;
    }
    let n: &'static str = Box::leak(name.to_string().into_boxed_str());
    names.insert(n);
    n
}

// ───────────── reading the GLB ─────────────

struct Glb {
    json: Value,
    buffers: Vec<Vec<u8>>,
    textures: Vec<Texture>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Wrap {
    Repeat,
    Clamp,
    Mirror,
}

struct Texture {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
    wrap: [Wrap; 2],
}

impl Texture {
    /// The colour at (u, v), linear light, and its alpha.
    fn sample(&self, uv: [f64; 2]) -> ([f64; 3], f64) {
        let wrap = |t: f64, mode: Wrap| match mode {
            Wrap::Repeat => t - t.floor(),
            Wrap::Clamp => t.clamp(0.0, 1.0),
            Wrap::Mirror => {
                let m = t.rem_euclid(2.0);
                if m > 1.0 {
                    2.0 - m
                } else {
                    m
                }
            }
        };
        let u = wrap(uv[0], self.wrap[0]);
        let v = wrap(uv[1], self.wrap[1]);
        let x = ((u * self.width as f64) as u32).min(self.width - 1);
        let y = ((v * self.height as f64) as u32).min(self.height - 1);
        let i = ((y * self.width + x) * 4) as usize;
        let px = &self.rgba[i..i + 4];
        (
            [to_linear(px[0]), to_linear(px[1]), to_linear(px[2])],
            px[3] as f64 / 255.0,
        )
    }
}

fn to_linear(c: u8) -> f64 {
    let c = c as f64 / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

/// One triangle in part millimetres, with what colours it.
struct Triangle {
    p: [[f64; 3]; 3],
    uv: Option<[[f64; 2]; 3]>,
    /// Vertex colour times the material's colour, linear, with alpha.
    color: [[f64; 4]; 3],
    texture: Option<usize>,
    /// Texels less opaque than this are holes (alpha mode MASK).
    cutoff: Option<f64>,
}

type Mat4 = [[f64; 4]; 4];

const IDENTITY: Mat4 = [
    [1.0, 0.0, 0.0, 0.0],
    [0.0, 1.0, 0.0, 0.0],
    [0.0, 0.0, 1.0, 0.0],
    [0.0, 0.0, 0.0, 1.0],
];

/// `a × b` (row-major: `m[row][col]`).
fn mul(a: &Mat4, b: &Mat4) -> Mat4 {
    let mut m = [[0.0; 4]; 4];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    m
}

fn apply(m: &Mat4, p: [f64; 3]) -> [f64; 3] {
    let row = |r: usize| m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3];
    [row(0), row(1), row(2)]
}

fn numbers(v: &Value) -> Vec<f64> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default()
}

/// A node's own transform.
fn node_matrix(node: &Value) -> Mat4 {
    let m = numbers(&node["matrix"]);
    if m.len() == 16 {
        // glTF stores it column after column.
        let mut out = [[0.0; 4]; 4];
        for (c, col) in m.chunks(4).enumerate() {
            for (r, &x) in col.iter().enumerate() {
                out[r][c] = x;
            }
        }
        return out;
    }
    let t = numbers(&node["translation"]);
    let q = numbers(&node["rotation"]);
    let s = numbers(&node["scale"]);
    let t = if t.len() == 3 {
        [t[0], t[1], t[2]]
    } else {
        [0.0; 3]
    };
    let [x, y, z, w] = if q.len() == 4 {
        [q[0], q[1], q[2], q[3]]
    } else {
        [0.0, 0.0, 0.0, 1.0]
    };
    let s = if s.len() == 3 {
        [s[0], s[1], s[2]]
    } else {
        [1.0; 3]
    };
    let r = [
        [
            1.0 - 2.0 * (y * y + z * z),
            2.0 * (x * y - z * w),
            2.0 * (x * z + y * w),
        ],
        [
            2.0 * (x * y + z * w),
            1.0 - 2.0 * (x * x + z * z),
            2.0 * (y * z - x * w),
        ],
        [
            2.0 * (x * z - y * w),
            2.0 * (y * z + x * w),
            1.0 - 2.0 * (x * x + y * y),
        ],
    ];
    let mut m = IDENTITY;
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = r[i][j] * s[j];
        }
        m[i][3] = t[i];
    }
    m
}

impl Glb {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        let u32_at = |i: usize| -> Option<u32> {
            bytes
                .get(i..i + 4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        if u32_at(0) != Some(0x4654_6C67) {
            return Err("This is not a GLB file (binary glTF).".into());
        }
        if u32_at(4) != Some(2) {
            return Err("Only glTF 2.0 files can be read.".into());
        }
        let mut json = None;
        let mut bin = None;
        let mut at = 12;
        while let (Some(len), Some(kind)) = (u32_at(at), u32_at(at + 4)) {
            let start = at + 8;
            let end = start
                .checked_add(len as usize)
                .filter(|&e| e <= bytes.len())
                .ok_or("The GLB file is cut short.")?;
            match kind {
                0x4E4F_534A => {
                    json = Some(
                        serde_json::from_slice::<Value>(&bytes[start..end]).map_err(|e| {
                            format!("The GLB file's description cannot be read ({e}).")
                        })?,
                    )
                }
                0x004E_4942 => bin = Some(bytes[start..end].to_vec()),
                _ => {}
            }
            at = end;
        }
        let json = json.ok_or("The GLB file has no description.")?;
        for ext in json["extensionsRequired"].as_array().into_iter().flatten() {
            let ext = ext.as_str().unwrap_or("");
            if matches!(
                ext,
                "KHR_draco_mesh_compression" | "EXT_meshopt_compression" | "KHR_texture_basisu"
            ) {
                return Err(format!(
                    "The file is compressed ({ext}), which cannot be read here. Export it again without compression."
                ));
            }
        }
        let mut buffers = Vec::new();
        for (i, buffer) in json["buffers"].as_array().into_iter().flatten().enumerate() {
            match buffer["uri"].as_str() {
                None if i == 0 => buffers.push(bin.clone().unwrap_or_default()),
                None => return Err("The GLB file has a buffer with no data.".into()),
                Some(uri) => buffers.push(data_uri(uri)?),
            }
        }
        let mut glb = Self {
            json,
            buffers,
            textures: Vec::new(),
        };
        glb.textures = glb.read_textures()?;
        Ok(glb)
    }

    fn view(&self, n: usize) -> Result<(&[u8], usize), String> {
        let view = &self.json["bufferViews"][n];
        let buffer = view["buffer"].as_u64().unwrap_or(0) as usize;
        let offset = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = view["byteLength"].as_u64().unwrap_or(0) as usize;
        let stride = view["byteStride"].as_u64().unwrap_or(0) as usize;
        let data = self
            .buffers
            .get(buffer)
            .and_then(|b| b.get(offset..offset + length))
            .ok_or("The GLB file points past the end of its data.")?;
        Ok((data, stride))
    }

    /// Every element of an accessor, as numbers (normalised integers as 0..1 or −1..1).
    fn accessor(&self, n: usize) -> Result<Vec<Vec<f64>>, String> {
        let acc = &self.json["accessors"][n];
        if acc.is_null() {
            return Err("The GLB file names data it does not have.".into());
        }
        if !acc["sparse"].is_null() {
            return Err("The file uses sparse data, which cannot be read here.".into());
        }
        let count = acc["count"].as_u64().unwrap_or(0) as usize;
        let comps = match acc["type"].as_str().unwrap_or("") {
            "SCALAR" => 1,
            "VEC2" => 2,
            "VEC3" => 3,
            "VEC4" => 4,
            "MAT4" => 16,
            other => {
                return Err(format!(
                    "The file has data of a kind not read here ({other})."
                ))
            }
        };
        let kind = acc["componentType"].as_u64().unwrap_or(0);
        let size = match kind {
            5120 | 5121 => 1,
            5122 | 5123 => 2,
            5125 | 5126 => 4,
            _ => return Err("The file has numbers of a kind not read here.".into()),
        };
        let normalized = acc["normalized"].as_bool().unwrap_or(false);
        let Some(view) = acc["bufferView"].as_u64() else {
            return Ok(vec![vec![0.0; comps]; count]);
        };
        let (data, stride) = self.view(view as usize)?;
        let offset = acc["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = if stride == 0 { size * comps } else { stride };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let mut el = Vec::with_capacity(comps);
            for c in 0..comps {
                let at = offset + i * stride + c * size;
                let b = data
                    .get(at..at + size)
                    .ok_or("The GLB file points past the end of its data.")?;
                let x = match kind {
                    5120 => {
                        let v = b[0] as i8 as f64;
                        if normalized {
                            (v / 127.0).max(-1.0)
                        } else {
                            v
                        }
                    }
                    5121 => {
                        let v = b[0] as f64;
                        if normalized {
                            v / 255.0
                        } else {
                            v
                        }
                    }
                    5122 => {
                        let v = i16::from_le_bytes([b[0], b[1]]) as f64;
                        if normalized {
                            (v / 32767.0).max(-1.0)
                        } else {
                            v
                        }
                    }
                    5123 => {
                        let v = u16::from_le_bytes([b[0], b[1]]) as f64;
                        if normalized {
                            v / 65535.0
                        } else {
                            v
                        }
                    }
                    5125 => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
                    _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
                };
                el.push(x);
            }
            out.push(el);
        }
        Ok(out)
    }

    fn read_textures(&self) -> Result<Vec<Texture>, String> {
        let mut out = Vec::new();
        for texture in self.json["textures"].as_array().into_iter().flatten() {
            let image = &self.json["images"][texture["source"].as_u64().unwrap_or(0) as usize];
            let bytes: Vec<u8> = if let Some(view) = image["bufferView"].as_u64() {
                self.view(view as usize)?.0.to_vec()
            } else if let Some(uri) = image["uri"].as_str() {
                data_uri(uri)?
            } else {
                return Err("The file has a picture with no data.".into());
            };
            let img = image::load_from_memory(&bytes)
                .map_err(|_| {
                    "A texture of the file cannot be read (only PNG and JPEG textures are read)."
                        .to_string()
                })?
                .to_rgba8();
            let sampler = texture["sampler"]
                .as_u64()
                .map(|s| &self.json["samplers"][s as usize]);
            let wrap = |key: &str| match sampler.and_then(|s| s[key].as_u64()) {
                Some(33071) => Wrap::Clamp,
                Some(33648) => Wrap::Mirror,
                _ => Wrap::Repeat,
            };
            out.push(Texture {
                width: img.width().max(1),
                height: img.height().max(1),
                rgba: img.into_raw(),
                wrap: [wrap("wrapS"), wrap("wrapT")],
            });
        }
        Ok(out)
    }

    /// Every triangle of the default scene, in part millimetres (Z up), not yet centred.
    fn triangles(&self) -> Result<Vec<Triangle>, String> {
        // glTF (Y up, metres) to the part's frame (Z up, mm): x → x, −z → y, y → z.
        let to_part: Mat4 = [
            [1000.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, -1000.0, 0.0],
            [0.0, 1000.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ];
        let scene = self.json["scene"].as_u64().unwrap_or(0) as usize;
        let roots: Vec<usize> = match self.json["scenes"][scene]["nodes"].as_array() {
            Some(nodes) => nodes
                .iter()
                .filter_map(|n| n.as_u64())
                .map(|n| n as usize)
                .collect(),
            // No scene: every node no other node holds.
            None => {
                let nodes = self.json["nodes"].as_array().map_or(0, Vec::len);
                let held: std::collections::HashSet<usize> = self.json["nodes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .flat_map(|n| numbers(&n["children"]))
                    .map(|c| c as usize)
                    .collect();
                (0..nodes).filter(|n| !held.contains(n)).collect()
            }
        };
        let mut out = Vec::new();
        let mut stack: Vec<(usize, Mat4, usize)> =
            roots.into_iter().map(|n| (n, to_part, 0)).collect();
        while let Some((n, parent, depth)) = stack.pop() {
            if depth > 64 {
                return Err("The file's parts are nested too deep (a loop?).".into());
            }
            let node = &self.json["nodes"][n];
            if node.is_null() {
                continue;
            }
            let m = mul(&parent, &node_matrix(node));
            if let Some(mesh) = node["mesh"].as_u64() {
                self.mesh_triangles(mesh as usize, &m, &mut out)?;
                if out.len() > MAX_TRIANGLES {
                    return Ok(out);
                }
            }
            for child in numbers(&node["children"]) {
                stack.push((child as usize, m, depth + 1));
            }
        }
        Ok(out)
    }

    fn mesh_triangles(&self, mesh: usize, m: &Mat4, out: &mut Vec<Triangle>) -> Result<(), String> {
        for prim in self.json["meshes"][mesh]["primitives"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let mode = prim["mode"].as_u64().unwrap_or(4);
            if !matches!(mode, 4..=6) {
                continue; // points and lines have no surface
            }
            let attrs = &prim["attributes"];
            let Some(pos) = attrs["POSITION"].as_u64() else {
                continue;
            };
            let positions: Vec<[f64; 3]> = self
                .accessor(pos as usize)?
                .into_iter()
                .map(|p| apply(m, [p[0], p[1], p[2]]))
                .collect();
            let material = prim["material"]
                .as_u64()
                .map(|n| &self.json["materials"][n as usize]);
            let pbr = material.map(|m| &m["pbrMetallicRoughness"]);
            let factor = pbr
                .map(|p| numbers(&p["baseColorFactor"]))
                .filter(|f| f.len() == 4)
                .unwrap_or_else(|| vec![1.0, 1.0, 1.0, 1.0]);
            let base_texture = pbr.map(|p| &p["baseColorTexture"]);
            let texture = base_texture
                .and_then(|t| t["index"].as_u64())
                .map(|t| t as usize)
                .filter(|&t| t < self.textures.len());
            let tex_coord = base_texture
                .and_then(|t| t["texCoord"].as_u64())
                .unwrap_or(0);
            let uvs = match (texture, attrs[format!("TEXCOORD_{tex_coord}")].as_u64()) {
                (Some(_), Some(a)) => Some(self.accessor(a as usize)?),
                _ => None,
            };
            let colors = match attrs["COLOR_0"].as_u64() {
                Some(a) => Some(self.accessor(a as usize)?),
                None => None,
            };
            let cutoff = material
                .filter(|m| m["alphaMode"].as_str() == Some("MASK"))
                .map(|m| m["alphaCutoff"].as_f64().unwrap_or(0.5));
            let indices: Vec<usize> = match prim["indices"].as_u64() {
                Some(a) => self
                    .accessor(a as usize)?
                    .into_iter()
                    .map(|i| i[0] as usize)
                    .collect(),
                None => (0..positions.len()).collect(),
            };
            let corners: Vec<[usize; 3]> = match mode {
                4 => indices
                    .chunks_exact(3)
                    .map(|t| [t[0], t[1], t[2]])
                    .collect(),
                5 => (2..indices.len())
                    .map(|i| {
                        if i % 2 == 0 {
                            [indices[i - 2], indices[i - 1], indices[i]]
                        } else {
                            [indices[i - 1], indices[i - 2], indices[i]]
                        }
                    })
                    .collect(),
                _ => (2..indices.len())
                    .map(|i| [indices[0], indices[i - 1], indices[i]])
                    .collect(),
            };
            for t in corners {
                if t.iter().any(|&i| i >= positions.len()) {
                    return Err("The GLB file names a corner it does not have.".into());
                }
                let colour_of = |i: usize| -> [f64; 4] {
                    let v = colors
                        .as_ref()
                        .and_then(|c| c.get(i))
                        .map(|c| [c[0], c[1], c[2], c.get(3).copied().unwrap_or(1.0)])
                        .unwrap_or([1.0; 4]);
                    [
                        v[0] * factor[0],
                        v[1] * factor[1],
                        v[2] * factor[2],
                        v[3] * factor[3],
                    ]
                };
                out.push(Triangle {
                    p: [positions[t[0]], positions[t[1]], positions[t[2]]],
                    uv: uvs.as_ref().and_then(|uv| {
                        let at = |i: usize| uv.get(i).map(|u| [u[0], u[1]]);
                        Some([at(t[0])?, at(t[1])?, at(t[2])?])
                    }),
                    color: [colour_of(t[0]), colour_of(t[1]), colour_of(t[2])],
                    texture: texture.filter(|_| uvs.is_some()),
                    cutoff,
                });
                if out.len() > MAX_TRIANGLES {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

fn data_uri(uri: &str) -> Result<Vec<u8>, String> {
    let Some(rest) = uri.strip_prefix("data:") else {
        return Err(
            "The file points to other files. Upload a GLB that holds everything (the app makes one from glTF, OBJ and other files)."
                .into(),
        );
    };
    let (_, data) = rest
        .split_once(";base64,")
        .ok_or("The file holds data in a form not read here.")?;
    base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|_| "The file holds data that cannot be decoded.".to_string())
}

// ───────────── drawing from above ─────────────

fn draw_from_above(
    triangles: &[Triangle],
    textures: &[Texture],
) -> Result<([f64; 3], TopView), String> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for t in triangles {
        for p in &t.p {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    if !lo.iter().chain(hi.iter()).all(|v| v.is_finite()) {
        return Err("The file's corners are not numbers.".into());
    }
    let size = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let longest = size[0].max(size[1]).max(size[2]);
    if longest < MIN_SIZE_MM || size[0].max(size[1]) <= 0.0 {
        return Err(format!(
            "The part is {longest:.2} mm at its longest: too small to be a practice part. Was it drawn in another unit?"
        ));
    }
    if longest > MAX_SIZE_MM {
        return Err(format!(
            "The part is {longest:.0} mm at its longest: too big for a practice part (at most {MAX_SIZE_MM:.0} mm). Was it drawn in another unit?"
        ));
    }
    // Its middle (from above) at 0, its bottom at Z 0.
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]];
    let spot = (size[0].max(size[1]) / VIEW_SPOTS).max(FINEST_SPOT);
    let cols = (size[0] / spot).ceil() as usize + 2;
    let rows = (size[1] / spot).ceil() as usize + 2;
    let origin = [-size[0] / 2.0 - spot, -size[1] / 2.0 - spot];
    let n = cols * rows;
    let mut height = vec![f32::NAN; n];
    let mut color = vec![[0u8; 3]; n];
    let lamp = {
        let l = LAMP[0].hypot(LAMP[1]).hypot(LAMP[2]);
        [LAMP[0] / l, LAMP[1] / l, LAMP[2] / l]
    };
    for t in triangles {
        let p: Vec<[f64; 3]> =
            t.p.iter()
                .map(|q| [q[0] - mid[0], q[1] - mid[1], q[2] - mid[2]])
                .collect();
        // Its face, seen from above whichever way it was wound.
        let e1 = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
        let e2 = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
        let mut normal = [
            e1[1] * e2[2] - e1[2] * e2[1],
            e1[2] * e2[0] - e1[0] * e2[2],
            e1[0] * e2[1] - e1[1] * e2[0],
        ];
        let len = normal[0].hypot(normal[1]).hypot(normal[2]);
        if len <= 0.0 {
            continue;
        }
        if normal[2] < 0.0 {
            normal = normal.map(|v| -v);
        }
        let shade = 0.3
            + 0.75
                * ((normal[0] * lamp[0] + normal[1] * lamp[1] + normal[2] * lamp[2]) / len)
                    .max(0.0);
        // The triangle on the grid (spot centres at index + 0.5).
        let g: Vec<[f64; 2]> = p
            .iter()
            .map(|q| {
                [
                    (q[0] - origin[0]) / spot - 0.5,
                    (q[1] - origin[1]) / spot - 0.5,
                ]
            })
            .collect();
        let area =
            (g[1][0] - g[0][0]) * (g[2][1] - g[0][1]) - (g[2][0] - g[0][0]) * (g[1][1] - g[0][1]);
        if area.abs() < 1e-12 {
            continue;
        }
        let c0 = g
            .iter()
            .map(|q| q[0])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let c1 = (g
            .iter()
            .map(|q| q[0])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as usize)
            .min(cols - 1);
        let r0 = g
            .iter()
            .map(|q| q[1])
            .fold(f64::INFINITY, f64::min)
            .floor()
            .max(0.0) as usize;
        let r1 = (g
            .iter()
            .map(|q| q[1])
            .fold(f64::NEG_INFINITY, f64::max)
            .ceil() as usize)
            .min(rows - 1);
        for r in r0..=r1 {
            for c in c0..=c1 {
                let (x, y) = (c as f64, r as f64);
                let w0 = ((g[1][0] - x) * (g[2][1] - y) - (g[2][0] - x) * (g[1][1] - y)) / area;
                let w1 = ((g[2][0] - x) * (g[0][1] - y) - (g[0][0] - x) * (g[2][1] - y)) / area;
                let w2 = 1.0 - w0 - w1;
                const EDGE: f64 = -1e-9;
                if w0 < EDGE || w1 < EDGE || w2 < EDGE {
                    continue;
                }
                let z = w0 * p[0][2] + w1 * p[1][2] + w2 * p[2][2];
                let i = r * cols + c;
                if height[i].is_finite() && (height[i] as f64) >= z {
                    continue;
                }
                let mut rgba = [0.0; 4];
                for (k, v) in rgba.iter_mut().enumerate() {
                    *v = w0 * t.color[0][k] + w1 * t.color[1][k] + w2 * t.color[2][k];
                }
                if let (Some(tex), Some(uv)) = (t.texture.and_then(|n| textures.get(n)), t.uv) {
                    let at = [
                        w0 * uv[0][0] + w1 * uv[1][0] + w2 * uv[2][0],
                        w0 * uv[0][1] + w1 * uv[1][1] + w2 * uv[2][1],
                    ];
                    let (texel, alpha) = tex.sample(at);
                    for k in 0..3 {
                        rgba[k] *= texel[k];
                    }
                    rgba[3] *= alpha;
                }
                if t.cutoff.is_some_and(|cut| rgba[3] < cut) {
                    continue;
                }
                height[i] = z as f32;
                color[i] = [
                    to_srgb(rgba[0] * shade),
                    to_srgb(rgba[1] * shade),
                    to_srgb(rgba[2] * shade),
                ];
            }
        }
    }
    let inside = inside_distances(&height, cols, rows, spot);
    Ok((
        size,
        TopView {
            spot,
            cols,
            rows,
            origin,
            color,
            height,
            inside,
        },
    ))
}

/// For each spot, how far inside the outline it is (mm, to the middle of the nearest spot
/// outside, less half a spot); −1 outside. Two passes of a 3-4 chamfer: close enough to
/// tell a tool near the edge from one well on the part.
fn inside_distances(height: &[f32], cols: usize, rows: usize, spot: f64) -> Vec<f32> {
    const FAR: u32 = u32::MAX / 4;
    let mut d: Vec<u32> = height
        .iter()
        .map(|h| if h.is_finite() { FAR } else { 0 })
        .collect();
    let at = |r: isize, c: isize| -> Option<usize> {
        (r >= 0 && c >= 0 && (r as usize) < rows && (c as usize) < cols)
            .then(|| r as usize * cols + c as usize)
    };
    for r in 0..rows as isize {
        for c in 0..cols as isize {
            let i = at(r, c).unwrap();
            if d[i] == 0 {
                continue;
            }
            let mut best = d[i];
            for (dr, dc, w) in [(-1, -1, 4), (-1, 0, 3), (-1, 1, 4), (0, -1, 3)] {
                // Off the grid is outside.
                let v = at(r + dr, c + dc).map_or(0, |j| d[j]);
                best = best.min(v + w);
            }
            d[i] = best;
        }
    }
    for r in (0..rows as isize).rev() {
        for c in (0..cols as isize).rev() {
            let i = at(r, c).unwrap();
            if d[i] == 0 {
                continue;
            }
            let mut best = d[i];
            for (dr, dc, w) in [(1, 1, 4), (1, 0, 3), (1, -1, 4), (0, 1, 3)] {
                let v = at(r + dr, c + dc).map_or(0, |j| d[j]);
                best = best.min(v + w);
            }
            d[i] = best;
        }
    }
    d.iter()
        .map(|&v| {
            if v == 0 {
                -1.0
            } else {
                ((v as f64 / 3.0 - 0.5) * spot) as f32
            }
        })
        .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use serde_json::json;

    /// A GLB made of a description and its data.
    pub(crate) fn glb(json: Value, bin: &[u8]) -> Vec<u8> {
        let mut j = serde_json::to_vec(&json).unwrap();
        while !j.len().is_multiple_of(4) {
            j.push(b' ');
        }
        let mut b = bin.to_vec();
        while !b.len().is_multiple_of(4) {
            b.push(0);
        }
        let total = 12 + 8 + j.len() + 8 + b.len();
        let mut out = Vec::new();
        out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total as u32).to_le_bytes());
        out.extend_from_slice(&(j.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        out.extend_from_slice(&j);
        out.extend_from_slice(&(b.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&b);
        out
    }

    fn floats(values: &[f32]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// A box `l` × `w` × `h` metres (glTF axes: length along X, height along Y, width along
    /// Z), its top face textured with `png` when given (left half one colour, right half
    /// another), its other faces in `color`.
    pub(crate) fn box_glb(l: f32, w: f32, h: f32, color: [f32; 4], png: Option<&[u8]>) -> Vec<u8> {
        let (x, y, z) = (l / 2.0, h, w / 2.0);
        // Top (y = h), then bottom, then four sides; each face two triangles.
        let faces: [[[f32; 3]; 4]; 6] = [
            [[-x, y, z], [x, y, z], [x, y, -z], [-x, y, -z]],
            [[-x, 0.0, -z], [x, 0.0, -z], [x, 0.0, z], [-x, 0.0, z]],
            [[-x, 0.0, z], [x, 0.0, z], [x, y, z], [-x, y, z]],
            [[x, 0.0, -z], [-x, 0.0, -z], [-x, y, -z], [x, y, -z]],
            [[x, 0.0, z], [x, 0.0, -z], [x, y, -z], [x, y, z]],
            [[-x, 0.0, -z], [-x, 0.0, z], [-x, y, z], [-x, y, -z]],
        ];
        let mut pos = Vec::new();
        let mut uv = Vec::new();
        for f in &faces {
            for p in f {
                pos.extend_from_slice(p);
            }
            uv.extend_from_slice(&[0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0]);
        }
        let top_idx: Vec<u16> = vec![0, 1, 2, 0, 2, 3];
        let rest_idx: Vec<u16> = (1..6u16)
            .flat_map(|f| {
                let b = f * 4;
                [b, b + 1, b + 2, b, b + 2, b + 3]
            })
            .collect();
        let mut bin = floats(&pos);
        let uv_at = bin.len();
        bin.extend(floats(&uv));
        let top_at = bin.len();
        bin.extend(top_idx.iter().flat_map(|i| i.to_le_bytes()));
        let rest_at = bin.len();
        bin.extend(rest_idx.iter().flat_map(|i| i.to_le_bytes()));
        while !bin.len().is_multiple_of(4) {
            bin.push(0);
        }
        let png_at = bin.len();
        if let Some(png) = png {
            bin.extend_from_slice(png);
        }
        let mut j = json!({
            "asset": {"version": "2.0"},
            "scene": 0,
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "buffers": [{"byteLength": bin.len()}],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": uv_at},
                {"buffer": 0, "byteOffset": uv_at, "byteLength": top_at - uv_at},
                {"buffer": 0, "byteOffset": top_at, "byteLength": rest_at - top_at},
                {"buffer": 0, "byteOffset": rest_at, "byteLength": rest_idx.len() * 2},
                {"buffer": 0, "byteOffset": png_at, "byteLength": png.map_or(0, |p| p.len())}
            ],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 24, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 24, "type": "VEC2"},
                {"bufferView": 2, "componentType": 5123, "count": 6, "type": "SCALAR"},
                {"bufferView": 3, "componentType": 5123, "count": rest_idx.len(), "type": "SCALAR"}
            ],
            "materials": [
                {"pbrMetallicRoughness": {"baseColorFactor": [1.0, 1.0, 1.0, 1.0]}},
                {"pbrMetallicRoughness": {"baseColorFactor": color}}
            ],
            "meshes": [{"primitives": [
                {"attributes": {"POSITION": 0, "TEXCOORD_0": 1}, "indices": 2, "material": 0},
                {"attributes": {"POSITION": 0}, "indices": 3, "material": 1}
            ]}]
        });
        if png.is_some() {
            j["images"] = json!([{"bufferView": 4, "mimeType": "image/png"}]);
            j["textures"] = json!([{"source": 0}]);
            j["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"] = json!({"index": 0});
        } else {
            j["materials"][0] = j["materials"][1].clone();
        }
        glb(j, &bin)
    }

    /// A 2 × 1 PNG: left red, right blue.
    pub(crate) fn two_colour_png() -> Vec<u8> {
        let mut img = image::RgbaImage::new(2, 1);
        img.put_pixel(0, 0, image::Rgba([220, 30, 30, 255]));
        img.put_pixel(1, 0, image::Rgba([30, 30, 220, 255]));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_box_is_measured_in_millimetres_and_centred() {
        let model =
            PartModel::from_glb(&box_glb(0.04, 0.02, 0.01, [0.2, 0.6, 0.2, 1.0], None)).unwrap();
        for (got, want) in model.size.iter().zip([40.0, 20.0, 10.0]) {
            assert!((got - want).abs() < 1e-3, "{:?}", model.size);
        }
        assert_eq!(model.triangles, 12);
        assert!(!model.textured);
        // Inside its outline, at its height; outside beyond it.
        assert!(model.depth(0.0, 0.0).unwrap() > 9.0);
        assert!((model.height_at(5.0, 3.0).unwrap() - 10.0).abs() < 1e-3);
        assert!(model.depth(19.0, 0.0).is_some());
        assert!(model.depth(21.0, 0.0).is_none());
        assert!(model.depth(0.0, 11.0).is_none());
        // Near an edge it is barely inside.
        let near = model.depth(19.5, 0.0).unwrap();
        assert!(near < 1.0, "{near}");
        // Its top is lit green.
        let [r, g, b] = model.look(0.0, 0.0).unwrap();
        assert!(g > r + 60 && g > b + 60, "{r} {g} {b}");
    }

    #[test]
    fn the_texture_is_drawn_where_it_lies() {
        let png = two_colour_png();
        let model =
            PartModel::from_glb(&box_glb(0.04, 0.02, 0.01, [0.5, 0.5, 0.5, 1.0], Some(&png)))
                .unwrap();
        assert!(model.textured);
        // u runs along +X: the left half red, the right half blue.
        let [r, _, b] = model.look(-10.0, 0.0).unwrap();
        assert!(r > b + 80, "left {r} {b}");
        let [r, _, b] = model.look(10.0, 0.0).unwrap();
        assert!(b > r + 80, "right {r} {b}");
        // The thumbnail is the view from above.
        let thumb = image::load_from_memory(&model.top_png()).unwrap();
        assert!(thumb.width() > thumb.height());
    }

    #[test]
    fn a_node_moved_and_turned_is_read_where_it_is_and_measured_again() {
        // The same box turned 90° about glTF Y and moved: from above it is 20 long, 40 wide.
        let mut bytes = box_glb(0.04, 0.02, 0.01, [0.8, 0.8, 0.8, 1.0], None);
        let parsed = Glb::parse(&bytes).unwrap();
        let mut j = parsed.json.clone();
        let s = std::f64::consts::FRAC_1_SQRT_2;
        j["nodes"][0]["rotation"] = json!([0.0, s, 0.0, s]);
        j["nodes"][0]["translation"] = json!([1.0, 2.0, 3.0]);
        bytes = glb(j, &parsed.buffers[0]);
        let model = PartModel::from_glb(&bytes).unwrap();
        assert!((model.size[0] - 20.0).abs() < 1e-3, "{:?}", model.size);
        assert!((model.size[1] - 40.0).abs() < 1e-3, "{:?}", model.size);
        assert!(model.depth(0.0, 18.0).is_some() && model.depth(15.0, 0.0).is_none());
    }

    #[test]
    fn files_that_cannot_be_used_are_refused_with_a_reason() {
        assert!(PartModel::from_glb(b"not a model")
            .unwrap_err()
            .contains("not a GLB"));
        // Drawn in metres as if they were millimetres: far too small.
        let tiny = box_glb(0.0004, 0.0002, 0.0001, [1.0; 4], None);
        assert!(PartModel::from_glb(&tiny)
            .unwrap_err()
            .contains("too small"));
        let huge = box_glb(40.0, 20.0, 10.0, [1.0; 4], None);
        assert!(PartModel::from_glb(&huge).unwrap_err().contains("too big"));
        let parsed = Glb::parse(&box_glb(0.04, 0.02, 0.01, [1.0; 4], None)).unwrap();
        let mut j = parsed.json.clone();
        j["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
        let draco = glb(j, &parsed.buffers[0]);
        assert!(PartModel::from_glb(&draco)
            .unwrap_err()
            .contains("compressed"));
    }

    #[test]
    fn the_same_file_read_twice_is_one_part() {
        let bytes = box_glb(0.03, 0.03, 0.005, [0.9, 0.1, 0.1, 1.0], None);
        let (a, _) = load(&bytes).unwrap();
        let (b, _) = load(&bytes).unwrap();
        assert_eq!(a, b);
        assert!(get(a).is_some());
        assert_eq!(kept_name("Gear"), kept_name(&String::from("Gear")));
    }
}
