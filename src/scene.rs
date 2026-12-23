//! Núcleo sin GPU: instancias, culling, LOD, cascadas y picking. Se testea en nativo con `cargo test`.
use glam::{Mat4, Quat, Vec2, Vec3, Vec4, Vec4Swizzles, camera::rh, vec3};
use std::collections::HashMap;

pub const LODS: usize = 5;

/// 48 bytes: 3 texels RGBA32UI en la GPU, 12 `f32` vistos desde JS.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Instance {
    pub pos: [f32; 3],
    pub color: u32,
    pub rot: [f32; 4],
    pub scale: [f32; 3],
    pub material: u32,
}

impl Instance {
    fn radius(&self, mesh_radius: f32) -> f32 {
        let [x, y, z] = self.scale;
        mesh_radius * x.abs().max(y.abs()).max(z.abs())
    }
    pub fn translucent(&self) -> bool {
        self.color >> 24 < 255
    }
    pub fn emissive(&self) -> bool {
        self.material & 255 > 0
    }
    /// Esfera envolvente (x, y, z, radio). El culling recorre estas y no las instancias: caben tres veces más en caché.
    pub fn bounds(&self, mesh_radius: f32) -> Vec4 {
        Vec3::from(self.pos).extend(self.radius(mesh_radius))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Lod {
    pub first: u32,
    pub count: u32,
    /// Radio máximo en píxeles con el que este nivel sigue siendo indistinguible.
    pub max_px: f32,
}

pub struct Geometry {
    pub positions: Vec<Vec3>,
    pub indices: Vec<u32>,
    pub lods: Vec<Lod>,
    pub radius: f32,
}

impl Geometry {
    pub fn new(positions: &[f32], normals: &[f32], indices: &[u32], uvs: &[f32]) -> Result<Self, &'static str> {
        if positions.is_empty() || !positions.len().is_multiple_of(3) || positions.len() != normals.len() {
            return Err("positions y normals deben tener la misma longitud, múltiplo de 3");
        }
        if uvs.len() / 2 != positions.len() / 3 || !uvs.len().is_multiple_of(2) {
            return Err("uvs debe tener 2 valores por vértice");
        }
        if indices.is_empty() || !indices.len().is_multiple_of(3) {
            return Err("indices debe ser una lista de triángulos");
        }
        if indices.iter().any(|&i| i as usize >= positions.len() / 3) {
            return Err("hay índices fuera de rango");
        }
        if !positions.iter().all(|v| v.is_finite()) {
            return Err("positions contiene NaN o infinito");
        }
        let positions: Vec<Vec3> = positions.chunks_exact(3).map(Vec3::from_slice).collect();
        // shortcut: esfera centrada en el origen del modelo, medir el centro real si las mallas vienen descentradas
        let radius = positions.iter().map(|p| p.length()).fold(0., f32::max);
        let mut all = indices.to_vec();
        let mut lods = vec![Lod { first: 0, count: indices.len() as u32, max_px: f32::INFINITY }];
        for grid in [32., 12., 6., 3.] {
            let simple = simplify(&positions, normals, uvs, indices, radius, grid);
            let last = lods[lods.len() - 1];
            if !simple.is_empty() && simple.len() as u32 * 10 < last.count * 7 {
                // La celda mide 2·radio/grid: con radio ≤ grid/2 px el error no pasa de un píxel.
                lods.push(Lod { first: all.len() as u32, count: simple.len() as u32, max_px: grid / 2. });
                all.extend(simple);
            }
        }
        Ok(Self { positions, indices: all, lods, radius })
    }
}

/// Fusiona los vértices que caen en la misma celda y cara; reutiliza el mismo vertex buffer.
fn simplify(pos: &[Vec3], normals: &[f32], uvs: &[f32], indices: &[u32], radius: f32, grid: f32) -> Vec<u32> {
    // Representa a cada celda su vértice más céntrico: así casi ningún triángulo se da la vuelta.
    let mut cells: HashMap<_, (f32, u32)> = HashMap::new();
    let keys: Vec<_> = (0..pos.len())
        .map(|i| {
            let p = pos[i] / radius.max(1e-9) * grid * 0.5;
            // La uv redondeada separa los dos bordes de una costura: fundirlos estiraría la textura entera en un triángulo.
            let seam = Vec2::from_slice(&uvs[i * 2..]).round().as_ivec2();
            let key = (p.round().as_ivec3(), Vec3::from_slice(&normals[i * 3..]).round().as_ivec3(), seam);
            let off = p.distance_squared(p.round());
            let best = cells.entry(key).or_insert((off, i as u32));
            if off < best.0 {
                *best = (off, i as u32);
            }
            key
        })
        .collect();
    let remap: Vec<u32> = keys.iter().map(|k| cells[k].1).collect();
    let normal = |t: [u32; 3]| {
        let [a, b, c] = t.map(|i| pos[i as usize]);
        (b - a).cross(c - a)
    };
    indices
        .chunks_exact(3)
        .map(|t| [t[0], t[1], t[2]])
        .map(|t| (t, t.map(|i| remap[i as usize])))
        .filter(|&(old, new)| normal(old).dot(normal(new)) > 0.) // fuera los degenerados y los que se pliegan
        .flat_map(|(_, new)| new)
        .collect()
}

/// Posiciones, normales, índices y uvs. La uv (0, 0) es la esquina superior izquierda de la imagen, como en glTF.
pub type Shape = (Vec<f32>, Vec<f32>, Vec<u32>, Vec<f32>);

/// Añade un cuadrado de lado 1 que mira hacia `right × up`.
fn quad((p, n, idx, uv): &mut Shape, center: Vec3, right: Vec3, up: Vec3, tile: Vec2) {
    let base = p.len() as u32 / 3;
    for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)] {
        p.extend((center + right * x + up * y).to_array());
        n.extend(right.cross(up).to_array());
        uv.extend([(tile.x + x + 0.5) / tile.y, 0.5 - y]);
    }
    idx.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
}

/// Con `faces`, la imagen es una tira de 6 cuadros: derecha, izquierda, arriba, abajo, frente (+Z) y atrás.
pub fn cube(faces: bool) -> Shape {
    let mut shape = Shape::default();
    let sides = [
        (Vec3::NEG_Z, Vec3::Y),
        (Vec3::Z, Vec3::Y),
        (Vec3::X, Vec3::NEG_Z),
        (Vec3::X, Vec3::Z),
        (Vec3::X, Vec3::Y),
        (Vec3::NEG_X, Vec3::Y),
    ];
    for (i, (right, up)) in sides.into_iter().enumerate() {
        let tile = if faces { Vec2::new(i as f32, 6.) } else { Vec2::new(0., 1.) };
        quad(&mut shape, right.cross(up) * 0.5, right, up, tile);
    }
    shape
}

/// Cuadrado vertical con dos caras; por detrás la imagen se ve en espejo.
pub fn plane() -> Shape {
    let mut shape = Shape::default();
    quad(&mut shape, Vec3::ZERO, Vec3::X, Vec3::Y, Vec2::new(0., 1.));
    quad(&mut shape, Vec3::ZERO, Vec3::NEG_X, Vec3::Y, Vec2::new(0., 1.));
    for u in shape.3[8..].iter_mut().step_by(2) {
        *u = 1. - *u;
    }
    shape
}

pub fn sphere() -> Shape {
    const W: u32 = 48;
    const H: u32 = 24;
    let (mut p, mut idx, mut uv) = (vec![], vec![], vec![]);
    for y in 0..=H {
        for x in 0..=W {
            let (sin_u, cos_u) = ((x % W) as f32 / W as f32 * std::f32::consts::TAU).sin_cos();
            let (sin_v, cos_v) = (y as f32 / H as f32 * std::f32::consts::PI).sin_cos();
            p.extend([cos_u * sin_v, cos_v, -sin_u * sin_v]);
            uv.extend([x as f32 / W as f32, y as f32 / H as f32]);
            if x < W && y < H {
                let a = y * (W + 1) + x;
                let b = a + W + 1;
                if y > 0 {
                    idx.extend([a, b, a + 1]);
                }
                if y < H - 1 {
                    idx.extend([a + 1, b, b + 1]);
                }
            }
        }
    }
    (p.clone(), p, idx, uv)
}

/// Un volumen de vista. Los planos van traspuestos, cuatro por vector, para evaluarlos a la vez con SIMD.
pub struct View {
    nx: Vec4,
    ny: Vec4,
    nz: Vec4,
    d: Vec4,
    ends_x: Vec4,
    ends_y: Vec4,
    ends_z: Vec4,
    ends_d: Vec4,
    /// Tamaño en píxeles = radio · px / distancia (o radio · px si es ortográfica).
    pub px: f32,
    pub eye: Option<Vec3>,
    pub min_px: f32,
}

impl View {
    pub fn new(vp: Mat4, px: f32, eye: Option<Vec3>, min_px: f32) -> Self {
        let plane = |axis: usize, sign: f32| {
            let p = vp.row(3) + vp.row(axis) * sign;
            p / p.xyz().length()
        };
        let (near, far) = (plane(2, 1.), plane(2, -1.));
        let sides = Mat4::from_cols(plane(0, 1.), plane(0, -1.), plane(1, 1.), plane(1, -1.)).transpose();
        let ends = Mat4::from_cols(near, far, near, far).transpose();
        let [nx, ny, nz, d] = [sides.x_axis, sides.y_axis, sides.z_axis, sides.w_axis];
        let [ends_x, ends_y, ends_z, ends_d] = [ends.x_axis, ends.y_axis, ends.z_axis, ends.w_axis];
        Self { nx, ny, nz, d, ends_x, ends_y, ends_z, ends_d, px, eye, min_px }
    }

    /// Reparte los índices visibles en `out`, una lista por nivel de detalle. `scratch` es memoria reutilizable.
    pub fn cull(&self, bounds: &[Vec4], lods: &[Lod], scratch: &mut Vec<u32>, out: &mut [Vec<u32>; LODS]) {
        out.iter_mut().for_each(Vec::clear);
        if scratch.len() < bounds.len() {
            scratch.resize(bounds.len(), 0);
        }
        // Fase 1, sin saltos: si un objeto se ve o no es impredecible, y fallar la predicción cuesta más que el cálculo.
        let mut count = 0;
        for (i, b) in bounds.iter().enumerate() {
            let [x, y, z, r] = b.to_array();
            let sides = self.nx * x + self.ny * y + self.nz * z + self.d;
            let ends = self.ends_x * x + self.ends_y * y + self.ends_z * z + self.ends_d;
            // Escrito en positivo para que una transformación con NaN quede descartada.
            let inside = sides.min(ends).cmpge(Vec4::splat(-r)).all() & (r > 0.);
            scratch[count] = i as u32;
            count += inside as usize;
        }
        // Fase 2: los objetos vecinos suelen compartir nivel, así que aquí los saltos sí se predicen bien.
        // Umbrales de los niveles 1 a 4; los que la malla no tiene quedan a 0 y nunca se cumplen.
        let mut lod_px2 = Vec4::ZERO;
        for (i, lod) in lods.iter().skip(1).enumerate() {
            lod_px2[i] = lod.max_px * lod.max_px;
        }
        let (px2, min2) = (self.px * self.px, self.min_px * self.min_px);
        for &i in &scratch[..count] {
            let b = bounds[i as usize];
            let dist2 = self.eye.map_or(1., |e| e.distance_squared(b.xyz()));
            let size2 = b.w * b.w * px2;
            if size2 >= min2 * dist2 {
                let lod = Vec4::splat(size2).cmplt(lod_px2 * dist2).bitmask().count_ones();
                out[lod as usize].push(i);
            }
        }
    }
}

/// Matriz de luz que envuelve el tramo [a, b] del frustum. Encajada a texel para que la sombra no tiemble.
pub fn cascade(inv_vp: Mat4, near: f32, far: f32, [a, b]: [f32; 2], sun: Vec3, size: f32) -> (Mat4, f32) {
    let mut corners = [Vec3::ZERO; 8];
    for (i, c) in corners.iter_mut().enumerate() {
        let x = (i & 1) as f32 * 2. - 1.;
        let y = (i >> 1 & 1) as f32 * 2. - 1.;
        let (p0, p1) = (inv_vp.project_point3(vec3(x, y, -1.)), inv_vp.project_point3(vec3(x, y, 1.)));
        *c = p0.lerp(p1, ([a, b][i >> 2] - near) / (far - near));
    }
    let center = corners.iter().sum::<Vec3>() / 8.;
    let r = corners.iter().map(|c| c.distance(center)).fold(0., f32::max);
    let r = (r * 16.).ceil() / 16.;
    let up = if sun.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
    let view = rh::view::look_to_mat4(Vec3::ZERO, -sun, up);
    let texel = 2. * r / size;
    let c = view.transform_point3(center);
    let (x, y) = ((c.x / texel).floor() * texel, (c.y / texel).floor() * texel);
    // Los objetos entre la luz y el tramo también proyectan sombra: se alarga el volumen hacia la luz.
    let proj = rh::proj::opengl::orthographic(x - r, x + r, y - r, y + r, -c.z - r - 200., -c.z + r);
    (proj * view, r)
}

/// Impacto más cercano: (índice de instancia, distancia).
pub fn pick(instances: &[Instance], geo: &Geometry, origin: Vec3, dir: Vec3, max: f32) -> Option<(u32, f32)> {
    let mut candidates = vec![];
    for (i, inst) in instances.iter().enumerate() {
        let r = inst.radius(geo.radius);
        let oc = Vec3::from(inst.pos) - origin;
        let along = oc.dot(dir);
        let half2 = r * r - (oc.length_squared() - along * along);
        if half2 > 0. && along + r > 0. {
            candidates.push((along - half2.sqrt(), i as u32));
        }
    }
    candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = (u32::MAX, max);
    // shortcut: recorre todos los triángulos del candidato, añadir un BVH por malla si pasan de ~100k triángulos
    for (enter, i) in candidates {
        if enter > best.1 {
            break;
        }
        let inst = &instances[i as usize];
        let inv = Quat::from_array(inst.rot).conjugate();
        let scale = Vec3::from(inst.scale);
        let o = inv * (origin - Vec3::from(inst.pos)) / scale;
        let d = inv * dir / scale;
        for t in geo.indices[..geo.lods[0].count as usize].chunks_exact(3) {
            let [a, b, c] = [t[0], t[1], t[2]].map(|k| geo.positions[k as usize]);
            if let Some(dist) = ray_triangle(o, d, a, b, c).filter(|&dist| dist < best.1) {
                best = (i, dist);
            }
        }
    }
    (best.0 != u32::MAX).then_some(best)
}

fn ray_triangle(o: Vec3, d: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Option<f32> {
    let (e1, e2) = (b - a, c - a);
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det <= 0. {
        return None; // de espaldas: tampoco se dibuja
    }
    let s = o - a;
    let u = s.dot(p);
    let q = s.cross(e1);
    let v = d.dot(q);
    let t = e2.dot(q);
    (u >= 0. && v >= 0. && u + v <= det && t > 0.).then(|| t / det)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(pos: [f32; 3], scale: f32) -> Instance {
        Instance { pos, color: 0, rot: [0., 0., 0., 1.], scale: [scale; 3], material: 0 }
    }
    fn geo((p, n, i, uv): Shape) -> Geometry {
        Geometry::new(&p, &n, &i, &uv).unwrap()
    }
    fn camera() -> Mat4 {
        rh::proj::opengl::perspective(1., 1., 0.1, 100.) * rh::view::look_at_mat4(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y)
    }

    #[test]
    fn primitives_face_outwards() {
        for g in [geo(cube(false)), geo(sphere())] {
            for lod in &g.lods {
                for t in g.indices[lod.first as usize..][..lod.count as usize].chunks_exact(3) {
                    let [a, b, c] = [t[0], t[1], t[2]].map(|k| g.positions[k as usize]);
                    assert!((b - a).cross(c - a).dot(a + b + c) > -1e-6);
                }
            }
        }
    }

    #[test]
    fn textures_are_not_mirrored() {
        // Vista de frente, u crece hacia la derecha y v hacia abajo: dP/dv × dP/du apunta hacia fuera en cada triángulo.
        for (p, n, i, uv) in [cube(false), cube(true), sphere()] {
            assert!(uv.iter().all(|v| (0. ..=1.).contains(v)));
            for t in i.chunks_exact(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|k| Vec2::from_slice(&uv[k as usize * 2..]));
                assert!((b - a).perp_dot(c - a) < 0., "{t:?} {:?}", &n[t[0] as usize * 3..][..3]);
            }
            assert_eq!(p.len() / 3, uv.len() / 2);
        }
        // La cara frontal ocupa el quinto cuadro de la tira, con su esquina superior izquierda en (-x, +y).
        let (p, _, _, uv) = cube(true);
        let corner = (0..24).find(|&k| (uv[k * 2] - 4. / 6.).abs() < 1e-6 && uv[k * 2 + 1] == 0. && p[k * 3 + 2] == 0.5 && p[k * 3] < 0.);
        assert_eq!(p[corner.unwrap() * 3 + 1], 0.5);
    }

    #[test]
    fn cull_keeps_only_visible_and_picks_lod() {
        let g = geo(sphere());
        assert!(g.lods.len() > 2 && g.lods.windows(2).all(|w| w[1].count < w[0].count));
        let view = View::new(camera(), 500., Some(Vec3::ZERO), 0.);
        let objects = [
            at([0., 0., -5.], 1.),     // delante y grande
            at([0., 0., 5.], 1.),      // detrás
            at([50., 0., -5.], 1.),    // fuera por el lado
            at([0., 0., -90.], 0.1),   // lejos y diminuto
            at([0., 0., -5.], 0.),     // oculto con escala 0
            at([0., 0., -500.], 1.),   // más allá de far
            at([3.2, 0., -5.], 1.),    // asoma por el borde
            at([f32::NAN, 0., 0.], 1.),
        ];
        let mut out = Default::default();
        view.cull(&objects.map(|o| o.bounds(g.radius)), &g.lods, &mut vec![], &mut out);
        assert_eq!(out[0], [0, 6]);
        assert_eq!(out[g.lods.len() - 1], [3]);
        assert_eq!(out.iter().map(Vec::len).sum::<usize>(), 3);
    }

    #[test]
    fn pick_returns_nearest_triangle() {
        let g = geo(cube(false));
        let mut objects = vec![at([0., 0., -20.], 2.), at([0., 0., -10.], 2.), at([0., 0., 10.], 2.)];
        let hit = pick(&objects, &g, Vec3::ZERO, Vec3::NEG_Z, f32::MAX).unwrap();
        assert_eq!(hit.0, 1);
        assert!((hit.1 - 9.).abs() < 1e-4);
        // Dentro de la esfera envolvente pero fuera del cubo.
        assert!(pick(&objects[..2], &g, vec3(1.2, 0., 0.), Vec3::NEG_Z, f32::MAX).is_none());
        // Girado 45° ese mismo rayo sí toca la arista.
        objects[1].rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_4).to_array();
        assert_eq!(pick(&objects, &g, vec3(1.2, 0., 0.), Vec3::NEG_Z, f32::MAX).unwrap().0, 1);
    }

    #[test]
    fn cascade_contains_its_slice() {
        let (m, _) = cascade(camera().inverse(), 0.1, 100., [0.1, 20.], vec3(0.3, 0.8, 0.2).normalize(), 2048.);
        for p in [vec3(0., 0., -0.1), vec3(5., 5., -15.), vec3(0., 0., -20.), vec3(-10., -10., -20.)] {
            assert!(m.project_point3(p).abs().max_element() <= 1.001, "{p}");
        }
    }

    #[test]
    fn rejects_bad_geometry() {
        assert!(Geometry::new(&[0.; 9], &[0.; 9], &[0, 1, 3], &[0.; 6]).is_err());
        assert!(Geometry::new(&[0.; 9], &[0.; 6], &[0, 1, 2], &[0.; 6]).is_err());
        assert!(Geometry::new(&[0.; 9], &[0.; 9], &[0, 1, 2], &[0.; 4]).is_err());
        assert!(Geometry::new(&[f32::NAN; 9], &[0.; 9], &[0, 1, 2], &[0.; 6]).is_err());
    }
}
