//! Rayo: motor 3D para la web. API de JavaScript y secuencia de render.
mod gl;
mod scene;

use gl::{Program, Targets, lost};
use glam::{Mat4, Vec3, camera::rh, vec3};
use scene::{Geometry, Instance, LODS, View};
use wasm_bindgen::prelude::*;
use web_sys::{
    HtmlCanvasElement, WebGl2RenderingContext as Gl, WebGlBuffer, WebGlFramebuffer, WebGlTexture, WebGlVertexArrayObject,
};

type Res<T> = Result<T, JsError>;

const SHADOW_SIZE: i32 = 2048;
const ENV_SIZE: i32 = 256;
const ROW: usize = 512; // instancias por fila de textura, igual que en mesh.vert

struct Mesh {
    geo: Geometry,
    vao: WebGlVertexArrayObject,
    instances: Vec<Instance>,
    bounds: Vec<glam::Vec4>,
    texture: Option<(WebGlTexture, usize)>, // y cuántas filas tiene
    dirty: bool,
}

struct Draw {
    mesh: usize,
    lod: usize,
    first: usize,
    count: usize,
}

#[derive(Clone, Copy)]
struct Camera {
    eye: Vec3,
    target: Vec3,
    fov: f32,
    near: f32,
    far: f32,
}

#[wasm_bindgen]
pub struct Hit {
    pub mesh: u32,
    pub index: u32,
    pub distance: f32,
}

#[wasm_bindgen]
pub struct Engine {
    gl: Gl,
    canvas: HtmlCanvasElement,
    mesh_program: Program,
    shadow_program: Program,
    sky_program: Program,
    env_program: Program,
    ao_program: Program,
    bloom_program: Program,
    composite_program: Program,
    shadow_map: WebGlTexture,
    env: WebGlTexture,
    env_fb: WebGlFramebuffer,
    env_dirty: bool,
    shadow_fbs: [WebGlFramebuffer; 3],
    targets: Option<Targets>,
    ids: WebGlBuffer,
    unpack: WebGlBuffer,
    meshes: Vec<Mesh>,
    // Memoria reutilizada entre frames: render() no reserva nada una vez en régimen.
    scratch: Vec<u32>,
    lists: [Vec<u32>; LODS],
    visible: Vec<u32>,
    draws: [Vec<Draw>; 4], // cámara + 3 cascadas
    camera: Camera,
    sun: Vec3,
    /// Densidad de niebla por unidad de distancia; 0 la apaga.
    pub fog: f32,
    pub exposure: f32,
    /// Hasta qué distancia de la cámara hay sombras; 0 las apaga.
    #[wasm_bindgen(js_name = shadowDistance)]
    pub shadow_distance: f32,
    /// Radio de la oclusión ambiental en unidades de la escena.
    #[wasm_bindgen(js_name = aoRadius)]
    pub ao_radius: f32,
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement) -> Res<Engine> {
        let gl = gl::context(&canvas)?;
        let mesh_vert = include_str!("shaders/mesh.vert");
        let screen = include_str!("shaders/screen.vert");

        let shadow_map = gl.create_texture().ok_or_else(lost)?;
        gl.bind_texture(Gl::TEXTURE_2D_ARRAY, Some(&shadow_map));
        gl.tex_storage_3d(Gl::TEXTURE_2D_ARRAY, 1, Gl::DEPTH_COMPONENT24, SHADOW_SIZE, SHADOW_SIZE, 3);
        gl::params(&gl, Gl::TEXTURE_2D_ARRAY, Gl::LINEAR);
        gl.tex_parameteri(Gl::TEXTURE_2D_ARRAY, Gl::TEXTURE_COMPARE_MODE, Gl::COMPARE_REF_TO_TEXTURE as i32);
        let cascade_fb = |layer| {
            let fb = gl.create_framebuffer().ok_or_else(lost)?;
            gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&fb));
            gl.framebuffer_texture_layer(Gl::FRAMEBUFFER, Gl::DEPTH_ATTACHMENT, Some(&shadow_map), 0, layer);
            Ok::<_, JsError>(fb)
        };
        let shadow_fbs = [cascade_fb(0)?, cascade_fb(1)?, cascade_fb(2)?];
        let env = gl.create_texture().ok_or_else(lost)?;
        gl.bind_texture(Gl::TEXTURE_CUBE_MAP, Some(&env));
        gl.tex_storage_2d(Gl::TEXTURE_CUBE_MAP, 9, Gl::RGB10_A2, ENV_SIZE, ENV_SIZE);
        gl.tex_parameteri(Gl::TEXTURE_CUBE_MAP, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR_MIPMAP_LINEAR as i32);
        gl.enable(Gl::CULL_FACE);
        gl.depth_func(Gl::LEQUAL);

        Ok(Engine {
            mesh_program: Program::new(&gl, mesh_vert, include_str!("shaders/mesh.frag"))?,
            shadow_program: Program::new(&gl, mesh_vert, "void main() {}")?,
            sky_program: Program::new(&gl, screen, concat!(include_str!("shaders/clouds.glsl"), include_str!("shaders/sky.frag")))?,
            env_program: Program::new(&gl, screen, concat!(include_str!("shaders/clouds.glsl"), include_str!("shaders/env.frag")))?,
            ao_program: Program::new(&gl, screen, include_str!("shaders/ao.frag"))?,
            bloom_program: Program::new(&gl, screen, include_str!("shaders/bloom.frag"))?,
            composite_program: Program::new(&gl, screen, include_str!("shaders/composite.frag"))?,
            shadow_map,
            env,
            env_fb: gl.create_framebuffer().ok_or_else(lost)?,
            env_dirty: true,
            shadow_fbs,
            targets: None,
            ids: gl.create_buffer().ok_or_else(lost)?,
            unpack: gl.create_buffer().ok_or_else(lost)?,
            meshes: vec![],
            scratch: vec![],
            lists: Default::default(),
            visible: vec![],
            draws: Default::default(),
            camera: Camera { eye: vec3(0., 2., 6.), target: Vec3::ZERO, fov: 50., near: 0.1, far: 1000. },
            sun: vec3(0.5, 0.7, 0.4).normalize(),
            fog: 0.,
            exposure: 0.8,
            shadow_distance: 150.,
            ao_radius: 1.,
            canvas,
            gl,
        })
    }

    /// Registra una malla y genera sus niveles de detalle. Triángulos en sentido antihorario.
    #[wasm_bindgen(js_name = addMesh)]
    pub fn add_mesh(&mut self, positions: &[f32], normals: &[f32], indices: &[u32]) -> Res<u32> {
        let geo = Geometry::new(positions, normals, indices).map_err(JsError::new)?;
        let gl = &self.gl;
        let vao = gl.create_vertex_array().ok_or_else(lost)?;
        gl.bind_vertex_array(Some(&vao));
        for (slot, data) in [(0, positions), (1, normals)] {
            gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&gl.create_buffer().ok_or_else(lost)?));
            gl.buffer_data_with_u8_array(Gl::ARRAY_BUFFER, bytes(data), Gl::STATIC_DRAW);
            gl.enable_vertex_attrib_array(slot);
            gl.vertex_attrib_pointer_with_i32(slot, 3, Gl::FLOAT, false, 0, 0);
        }
        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&gl.create_buffer().ok_or_else(lost)?));
        gl.buffer_data_with_u8_array(Gl::ELEMENT_ARRAY_BUFFER, bytes(&geo.indices), Gl::STATIC_DRAW);
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_divisor(2, 1);
        gl.bind_vertex_array(None);
        self.meshes.push(Mesh { geo, vao, instances: vec![], bounds: vec![], texture: None, dirty: true });
        Ok(self.meshes.len() as u32 - 1)
    }

    /// Cubo de lado 1.
    #[wasm_bindgen(js_name = addCube)]
    pub fn add_cube(&mut self) -> Res<u32> {
        let (p, n, i) = scene::cube();
        self.add_mesh(&p, &n, &i)
    }

    /// Esfera de radio 1.
    #[wasm_bindgen(js_name = addSphere)]
    pub fn add_sphere(&mut self) -> Res<u32> {
        let (p, n, i) = scene::sphere();
        self.add_mesh(&p, &n, &i)
    }

    /// Crea un objeto con su propio material PBR y devuelve su índice dentro de la malla. `color` es 0xRRGGBB.
    pub fn spawn(&mut self, mesh: u32, color: u32, metallic: f32, roughness: f32, emissive: f32) -> Res<u32> {
        let mesh = self.mesh(mesh)?;
        let byte = |v: f32| (v.clamp(0., 1.) * 255. + 0.5) as u32;
        mesh.instances.push(Instance {
            pos: [0.; 3],
            color,
            rot: [0., 0., 0., 1.],
            scale: [1.; 3],
            material: byte(metallic) << 16 | byte(roughness) << 8 | byte(emissive),
        });
        mesh.dirty = true;
        Ok(mesh.instances.len() as u32 - 1)
    }

    /// Quita un objeto. El último de la malla pasa a ocupar su índice.
    pub fn remove(&mut self, mesh: u32, index: u32) -> Res<()> {
        let mesh = self.mesh(mesh)?;
        if index as usize >= mesh.instances.len() {
            return Err(JsError::new("ese objeto no existe"));
        }
        mesh.instances.swap_remove(index as usize);
        mesh.dirty = true;
        Ok(())
    }

    /// Vista directa, sin copia, de las transformaciones: 12 floats por objeto,
    /// `x y z · qx qy qz qw sx sy sz ·`. Los huecos 3 y 11 son el material: no los toques.
    /// Pídela en cada frame en que muevas algo y no la guardes: marca la malla como modificada
    /// y deja de ser válida si la memoria de WASM crece.
    pub fn transforms(&mut self, mesh: u32) -> Res<js_sys::Float32Array> {
        let mesh = self.mesh(mesh)?;
        mesh.dirty = true;
        let floats = mesh.instances.len() * size_of::<Instance>() / 4;
        // SAFETY: `Instance` es repr(C), de 48 bytes, y cualquier patrón de bits es válido en todos sus campos.
        Ok(unsafe { js_sys::Float32Array::view(std::slice::from_raw_parts(mesh.instances.as_ptr().cast(), floats)) })
    }

    /// `fov` vertical en grados.
    #[wasm_bindgen(js_name = setCamera)]
    #[allow(clippy::too_many_arguments)]
    pub fn set_camera(&mut self, ex: f32, ey: f32, ez: f32, tx: f32, ty: f32, tz: f32, fov: f32, near: f32, far: f32) {
        self.camera = Camera { eye: vec3(ex, ey, ez), target: vec3(tx, ty, tz), fov, near, far };
    }

    /// Dirección hacia el sol. Cerca del horizonte, la luz y el cielo pasan a atardecer.
    #[wasm_bindgen(js_name = setSun)]
    pub fn set_sun(&mut self, x: f32, y: f32, z: f32) {
        self.sun = vec3(x, y, z).normalize_or(Vec3::Y);
        self.env_dirty = true;
    }

    /// Objetos que la cámara dibujó en el último frame.
    #[wasm_bindgen(getter)]
    pub fn drawn(&self) -> u32 {
        self.draws[0].iter().map(|d| d.count as u32).sum()
    }

    /// Triángulos del último frame, sombras incluidas.
    #[wasm_bindgen(getter)]
    pub fn triangles(&self) -> f64 {
        let count = |d: &Draw| d.count as f64 * self.meshes[d.mesh].geo.lods[d.lod].count as f64 / 3.;
        self.draws.iter().flatten().map(count).sum()
    }

    /// Objeto bajo el punto (x, y), en coordenadas de -1 a 1 con la Y hacia arriba.
    pub fn pick(&self, x: f32, y: f32) -> Option<Hit> {
        let inv = self.view_projection().1.inverse();
        let origin = self.camera.eye;
        let dir = (inv.project_point3(vec3(x, y, 1.)) - origin).normalize();
        let mut best = None;
        let mut distance = self.camera.far;
        for (m, mesh) in self.meshes.iter().enumerate() {
            if let Some((index, d)) = scene::pick(&mesh.instances, &mesh.geo, origin, dir, distance) {
                distance = d;
                best = Some(Hit { mesh: m as u32, index, distance });
            }
        }
        best
    }

    /// Dibuja un frame. Ajusta la resolución del canvas a su tamaño en pantalla.
    pub fn render(&mut self) -> Res<()> {
        self.fit()?;
        self.upload_instances()?;
        if self.env_dirty {
            self.bake_env();
        }

        let Camera { eye, target, near, far, .. } = self.camera;
        let (proj, vp) = self.view_projection();
        let inv_vp = vp.inverse();
        let size = self.targets.as_ref().ok_or_else(lost)?.size;

        let shadows = self.shadow_distance.min(far);
        let splits = [near, shadows * 0.1, shadows * 0.32, shadows];
        let mut cascades = [Mat4::ZERO; 3];
        let mut texels = [0.; 3];
        let mut views = vec![View::new(vp, proj.y_axis.y * size.1 as f32 / 2., Some(eye), 0.)];
        if shadows > near {
            for i in 0..3 {
                let slice = [splits[i].max(near), splits[i + 1].max(near)];
                let (m, r) = scene::cascade(inv_vp, near, far, slice, self.sun, SHADOW_SIZE as f32);
                cascades[i] = m;
                texels[i] = 2. * r / SHADOW_SIZE as f32;
                // El filtro de sombras mide unos 2,5 texels: un error menor que eso no se ve.
                views.push(View::new(m, 0.4 / texels[i], None, 0.2));
            }
        }
        self.cull(&views);

        let gl = &self.gl;
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.ids));
        gl.buffer_data_with_u8_array(Gl::ARRAY_BUFFER, bytes(&self.visible), Gl::STREAM_DRAW);
        gl.enable(Gl::DEPTH_TEST);
        gl.depth_mask(true);

        // 1. Sombras
        gl.use_program(Some(&self.shadow_program.raw));
        gl.viewport(0, 0, SHADOW_SIZE, SHADOW_SIZE);
        gl.enable(Gl::POLYGON_OFFSET_FILL);
        gl.polygon_offset(1.5, 2.);
        for (i, cascade) in cascades.iter().enumerate().take(views.len() - 1) {
            gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&self.shadow_fbs[i]));
            gl.clear(Gl::DEPTH_BUFFER_BIT);
            self.shadow_program.mat(gl, "u_vp", &cascade.to_cols_array());
            self.draw(&self.shadow_program, &self.draws[i + 1]);
        }
        gl.disable(Gl::POLYGON_OFFSET_FILL);

        // 2. Escena en HDR con MSAA; el cielo al final, solo donde no hay nada delante
        let t = self.targets.as_ref().ok_or_else(lost)?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.msaa));
        gl.viewport(0, 0, size.0, size.1);
        gl.clear(Gl::DEPTH_BUFFER_BIT);
        let p = &self.mesh_program;
        gl.use_program(Some(&p.raw));
        p.mat(gl, "u_vp", &vp.to_cols_array());
        p.mat(gl, "u_cascades", &cascades.map(|m| m.to_cols_array()).concat());
        p.v3(gl, "u_splits", if shadows > near { [splits[1], splits[2], splits[3]] } else { [0.; 3] });
        p.v3(gl, "u_texels", texels);
        p.v3(gl, "u_eye", eye);
        p.v3(gl, "u_forward", (target - eye).normalize());
        p.v3(gl, "u_sun", self.sun);
        p.f(gl, "u_fog", self.fog);
        p.tex(gl, "u_shadow", 1, Gl::TEXTURE_2D_ARRAY, &self.shadow_map);
        p.tex(gl, "u_env", 2, Gl::TEXTURE_CUBE_MAP, &self.env);
        self.draw(p, &self.draws[0]);

        gl.bind_vertex_array(None);
        gl.depth_mask(false);
        let p = &self.sky_program;
        gl.use_program(Some(&p.raw));
        p.mat(gl, "u_inv_vp", &inv_vp.to_cols_array());
        p.v3(gl, "u_eye", eye);
        p.v3(gl, "u_sun", self.sun);
        p.f(gl, "u_fog", self.fog);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        gl.disable(Gl::DEPTH_TEST);
        gl.depth_mask(true);

        gl.bind_framebuffer(Gl::READ_FRAMEBUFFER, Some(&t.msaa));
        gl.bind_framebuffer(Gl::DRAW_FRAMEBUFFER, Some(&t.resolved));
        let (w, h) = size;
        let mask = Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT;
        gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, mask, Gl::NEAREST);

        // 3. Oclusión ambiental y brillo a media resolución
        gl.viewport(0, 0, (w / 2).max(1), (h / 2).max(1));
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.ao_fb));
        let p = &self.ao_program;
        gl.use_program(Some(&p.raw));
        p.tex(gl, "u_depth", 0, Gl::TEXTURE_2D, &t.depth);
        p.v4(gl, "u_proj", [1. / proj.x_axis.x, 1. / proj.y_axis.y, near, far]);
        p.f(gl, "u_radius", self.ao_radius.max(1e-3));
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);

        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.bloom_fb));
        let p = &self.bloom_program;
        gl.use_program(Some(&p.raw));
        p.tex(gl, "u_color", 0, Gl::TEXTURE_2D, &t.color);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&t.bloom));
        gl.generate_mipmap(Gl::TEXTURE_2D);

        // 4. Composición final en el canvas
        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        gl.viewport(0, 0, w, h);
        let p = &self.composite_program;
        gl.use_program(Some(&p.raw));
        p.tex(gl, "u_color", 0, Gl::TEXTURE_2D, &t.color);
        p.tex(gl, "u_ao", 2, Gl::TEXTURE_2D, &t.ao);
        p.tex(gl, "u_bloom", 3, Gl::TEXTURE_2D, &t.bloom);
        p.f(gl, "u_exposure", self.exposure);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        Ok(())
    }
}

impl Engine {
    fn mesh(&mut self, id: u32) -> Res<&mut Mesh> {
        self.meshes.get_mut(id as usize).ok_or_else(|| JsError::new("esa malla no existe"))
    }

    /// (proyección, proyección · vista)
    fn view_projection(&self) -> (Mat4, Mat4) {
        let c = &self.camera;
        let aspect = self.canvas.width().max(1) as f32 / self.canvas.height().max(1) as f32;
        let up = if (c.target - c.eye).normalize_or_zero().y.abs() > 0.9999 { Vec3::NEG_Z } else { Vec3::Y };
        let proj = rh::proj::opengl::perspective(c.fov.to_radians(), aspect, c.near, c.far);
        (proj, proj * rh::view::look_at_mat4(c.eye, c.target, up))
    }

    fn fit(&mut self) -> Res<()> {
        let dpr = web_sys::window().map_or(1., |w| w.device_pixel_ratio()).min(2.);
        let px = |css: i32, now: u32| if css > 0 { (css as f64 * dpr).round() as u32 } else { now }.max(1);
        let w = px(self.canvas.client_width(), self.canvas.width());
        let h = px(self.canvas.client_height(), self.canvas.height());
        if self.canvas.width() != w || self.canvas.height() != h {
            self.canvas.set_width(w);
            self.canvas.set_height(h);
        }
        let size = (w as i32, h as i32);
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            if let Some(old) = self.targets.take() {
                old.delete(&self.gl);
            }
            self.targets = Some(Targets::new(&self.gl, size.0, size.1)?);
        }
        Ok(())
    }

    fn upload_instances(&mut self) -> Res<()> {
        let gl = &self.gl;
        gl.active_texture(Gl::TEXTURE0);
        gl.bind_buffer(Gl::PIXEL_UNPACK_BUFFER, Some(&self.unpack));
        for mesh in self.meshes.iter_mut().filter(|m| m.dirty) {
            mesh.dirty = false;
            mesh.bounds.clear();
            mesh.bounds.extend(mesh.instances.iter().map(|i| i.bounds(mesh.geo.radius)));
            if mesh.instances.is_empty() {
                continue;
            }
            let rows = mesh.instances.len().div_ceil(ROW);
            if mesh.texture.as_ref().is_none_or(|t| t.1 < rows) {
                if let Some((old, _)) = mesh.texture.take() {
                    gl.delete_texture(Some(&old));
                }
                let capacity = rows.next_power_of_two();
                let width = ROW as i32 * 3;
                mesh.texture = Some((gl::texture(gl, Gl::RGBA32UI, width, capacity as i32, 1, Gl::NEAREST)?, capacity));
            }
            gl.bind_texture(Gl::TEXTURE_2D, mesh.texture.as_ref().map(|t| &t.0));
            // A través de un pixel buffer: la copia a la textura la hace la GPU y este hilo no espera.
            gl.buffer_data_with_u8_array(Gl::PIXEL_UNPACK_BUFFER, bytes(&mesh.instances), Gl::STREAM_DRAW);
            let (full, rest) = (mesh.instances.len() / ROW, mesh.instances.len() % ROW);
            for (y, width, height) in [(0, ROW, full), (full, rest, 1)] {
                if width * height > 0 {
                    let offset = y * ROW * size_of::<Instance>();
                    gl.tex_sub_image_2d_with_i32_and_i32_and_u32_and_type_and_i32(
                        Gl::TEXTURE_2D, 0, 0, y as i32, width as i32 * 3, height as i32, Gl::RGBA_INTEGER, Gl::UNSIGNED_INT, offset as i32,
                    )
                    .map_err(|_| lost())?;
                }
            }
        }
        gl.bind_buffer(Gl::PIXEL_UNPACK_BUFFER, None);
        Ok(())
    }

    fn bake_env(&mut self) {
        let gl = &self.gl;
        let p = &self.env_program;
        gl.use_program(Some(&p.raw));
        p.v3(gl, "u_sun", self.sun);
        gl.viewport(0, 0, ENV_SIZE, ENV_SIZE);
        gl.disable(Gl::DEPTH_TEST);
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&self.env_fb));
        // Ejes (derecha, arriba, frente) de cada cara según la especificación de OpenGL.
        let faces = [
            (Vec3::NEG_Z, Vec3::NEG_Y, Vec3::X),
            (Vec3::Z, Vec3::NEG_Y, Vec3::NEG_X),
            (Vec3::X, Vec3::Z, Vec3::Y),
            (Vec3::X, Vec3::NEG_Z, Vec3::NEG_Y),
            (Vec3::X, Vec3::NEG_Y, Vec3::Z),
            (Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z),
        ];
        for (target, (s, t, front)) in (Gl::TEXTURE_CUBE_MAP_POSITIVE_X..).zip(faces) {
            gl.framebuffer_texture_2d(Gl::FRAMEBUFFER, Gl::COLOR_ATTACHMENT0, target, Some(&self.env), 0);
            let axes = Mat4::from_cols(s.extend(0.), t.extend(0.), front.extend(0.), glam::Vec4::W);
            p.mat(gl, "u_face", &axes.to_cols_array());
            gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        }
        gl.bind_texture(Gl::TEXTURE_CUBE_MAP, Some(&self.env));
        gl.generate_mipmap(Gl::TEXTURE_CUBE_MAP);
        self.env_dirty = false;
    }

    fn cull(&mut self, views: &[View]) {
        self.visible.clear();
        self.draws.iter_mut().for_each(Vec::clear);
        for (view, draws) in views.iter().zip(&mut self.draws) {
            for (m, mesh) in self.meshes.iter().enumerate() {
                view.cull(&mesh.bounds, &mesh.geo.lods, &mut self.scratch, &mut self.lists);
                for (lod, list) in self.lists.iter().enumerate().filter(|(_, l)| !l.is_empty()) {
                    draws.push(Draw { mesh: m, lod, first: self.visible.len(), count: list.len() });
                    self.visible.extend_from_slice(list);
                }
            }
        }
    }

    fn draw(&self, program: &Program, draws: &[Draw]) {
        let gl = &self.gl;
        for d in draws {
            let mesh = &self.meshes[d.mesh];
            let Some((texture, _)) = &mesh.texture else { continue };
            let lod = mesh.geo.lods[d.lod];
            program.tex(gl, "u_instances", 0, Gl::TEXTURE_2D, texture);
            gl.bind_vertex_array(Some(&mesh.vao));
            gl.vertex_attrib_i_pointer_with_i32(2, 1, Gl::UNSIGNED_INT, 0, d.first as i32 * 4);
            gl.draw_elements_instanced_with_i32(
                Gl::TRIANGLES, lod.count as i32, Gl::UNSIGNED_INT, lod.first as i32 * 4, d.count as i32,
            );
        }
    }
}

fn bytes<T: Copy>(data: &[T]) -> &[u8] {
    // SAFETY: solo se usa con f32, u32 e `Instance`, que no tienen relleno.
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), size_of_val(data)) }
}
