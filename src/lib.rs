//! Rayo: motor 3D para la web. API de JavaScript y secuencia de render.
mod gl;
mod scene;

use gl::{Post, Program, ShadowLayers, Targets, lost};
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
const LAMPS: usize = 16;
// shortcut: solo 4 lámparas con sombra, son 6 vistas cada una; subirlo exige otro formato para sus matrices en mesh.frag
const LAMP_SHADOWS: usize = 4;
const LAMP_SHADOW_SIZE: i32 = 1024;
const LAMP_NEAR: f32 = 0.05;
const FIRST_LAMP_VIEW: usize = 4; // vista 0: cámara; 1 a 3: cascadas del sol

struct Mesh {
    geo: Geometry,
    vao: WebGlVertexArrayObject,
    instances: Vec<Instance>,
    bounds: Vec<glam::Vec4>,
    texture: Option<(WebGlTexture, usize)>, // y cuántas filas tiene
    dirty: bool,
    map: Option<WebGlTexture>,
    blend: bool,         // la textura tiene zonas semitransparentes
    has_clear: bool,     // algún objeto es translúcido
    has_glow: bool,      // algún objeto emite luz
    previous: Option<(WebGlTexture, usize)>, // transformaciones del frame anterior, para el desenfoque de movimiento
    uploaded: u32,
    moved: u32,          // cuántas instancias de `previous` valen en este frame
    reshuffled: bool,    // los índices ya no corresponden a los del frame anterior
}

#[derive(Clone, Copy, Default)]
struct Lamp {
    pos: Vec3,
    color: Vec3,
    range: f32,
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
    mapped_program: Program,
    shadow_program: Program,
    cutout_program: Program,
    sky_program: Program,
    env_program: Program,
    ao_program: Program,
    bloom_program: Program,
    composite_program: Program,
    ao_only_program: Program,
    dof_program: Program,
    velocity_program: Program,
    velocity_sky_program: Program,
    tiles_program: Program,
    motion_program: Program,
    sun_shadows: ShadowLayers,
    lamp_shadows: Option<ShadowLayers>,
    white: WebGlTexture,
    env: WebGlTexture,
    env_fb: WebGlFramebuffer,
    env_dirty: bool,
    targets: Option<Targets>,
    ids: WebGlBuffer,
    unpack: WebGlBuffer,
    meshes: Vec<Mesh>,
    // Memoria reutilizada entre frames: render() no reserva nada una vez en régimen.
    scratch: Vec<u32>,
    lists: [Vec<u32>; LODS],
    visible: Vec<u32>,
    draws: Vec<Vec<Draw>>, // una lista por vista
    clear: Vec<(f32, Draw)>, // translúcidos con su distancia a la cámara, de lejos a cerca
    camera: Camera,
    previous_vp: Option<Mat4>,
    sun: Vec3,
    sun_tint: Vec3,
    ambient: Option<Vec3>,
    lamps: [Lamp; LAMPS],
    /// Densidad de niebla por unidad de distancia; 0 la apaga.
    pub fog: f32,
    pub exposure: f32,
    /// Hasta qué distancia de la cámara hay sombras; 0 las apaga.
    #[wasm_bindgen(js_name = shadowDistance)]
    pub shadow_distance: f32,
    /// Radio de la oclusión ambiental en unidades de la escena.
    #[wasm_bindgen(js_name = aoRadius)]
    pub ao_radius: f32,
    /// Fracción del frame con el obturador abierto; 0 lo apaga, 0.5 es lo habitual en cine.
    #[wasm_bindgen(js_name = motionBlur)]
    pub motion_blur: f32,
    /// Distancia a la que la imagen está enfocada.
    pub focus: f32,
    /// Diámetro de la lente en unidades de la escena; 0 lo enfoca todo.
    pub aperture: f32,
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(canvas: HtmlCanvasElement) -> Res<Engine> {
        let gl = gl::context(&canvas)?;
        let mesh_vert = include_str!("shaders/mesh.vert");
        let screen = include_str!("shaders/screen.vert");

        let mapped_frag = concat!(include_str!("shaders/map.glsl"), include_str!("shaders/mesh.frag"));
        let sun_shadows = ShadowLayers::new(&gl, SHADOW_SIZE, 3)?;
        let white = gl::texture(&gl, Gl::RGBA8, 1, 1, 1, Gl::NEAREST)?;
        let pixel = Some([255u8; 4].as_slice());
        gl.tex_sub_image_2d_with_i32_and_i32_and_u32_and_type_and_opt_u8_array(
            Gl::TEXTURE_2D, 0, 0, 0, 1, 1, Gl::RGBA, Gl::UNSIGNED_BYTE, pixel,
        )
        .map_err(|_| lost())?;
        let env = gl.create_texture().ok_or_else(lost)?;
        gl.bind_texture(Gl::TEXTURE_CUBE_MAP, Some(&env));
        gl.tex_storage_2d(Gl::TEXTURE_CUBE_MAP, 9, Gl::RGB10_A2, ENV_SIZE, ENV_SIZE);
        gl.tex_parameteri(Gl::TEXTURE_CUBE_MAP, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR_MIPMAP_LINEAR as i32);
        gl.enable(Gl::CULL_FACE);
        gl.depth_func(Gl::LEQUAL);

        Ok(Engine {
            mesh_program: Program::new(&gl, "", mesh_vert, include_str!("shaders/mesh.frag"))?,
            mapped_program: Program::new(&gl, "#define MAPPED\n", mesh_vert, mapped_frag)?,
            shadow_program: Program::new(&gl, "", mesh_vert, "void main() {}")?,
            cutout_program: Program::new(
                &gl, "", mesh_vert, concat!(include_str!("shaders/map.glsl"), include_str!("shaders/cutout.frag")),
            )?,
            sky_program: Program::new(&gl, "", screen, concat!(include_str!("shaders/clouds.glsl"), include_str!("shaders/sky.frag")))?,
            env_program: Program::new(&gl, "", screen, concat!(include_str!("shaders/clouds.glsl"), include_str!("shaders/env.frag")))?,
            ao_program: Program::new(&gl, "", screen, include_str!("shaders/ao.frag"))?,
            bloom_program: Program::new(&gl, "", screen, include_str!("shaders/bloom.frag"))?,
            composite_program: Program::new(&gl, "", screen, include_str!("shaders/composite.frag"))?,
            ao_only_program: Program::new(&gl, "#define AO_ONLY\n", screen, include_str!("shaders/composite.frag"))?,
            dof_program: Program::new(&gl, "", screen, include_str!("shaders/dof.frag"))?,
            velocity_program: Program::new(
                &gl, "#define VELOCITY\n", mesh_vert, concat!(include_str!("shaders/velocity.glsl"), include_str!("shaders/velocity.frag")),
            )?,
            velocity_sky_program: Program::new(
                &gl, "", screen, concat!(include_str!("shaders/velocity.glsl"), include_str!("shaders/velocity_sky.frag")),
            )?,
            tiles_program: Program::new(&gl, "", screen, include_str!("shaders/tiles.frag"))?,
            motion_program: Program::new(&gl, "", screen, include_str!("shaders/motion.frag"))?,
            sun_shadows,
            lamp_shadows: None,
            white,
            env,
            env_fb: gl.create_framebuffer().ok_or_else(lost)?,
            env_dirty: true,
            targets: None,
            ids: gl.create_buffer().ok_or_else(lost)?,
            unpack: gl.create_buffer().ok_or_else(lost)?,
            meshes: vec![],
            scratch: vec![],
            lists: Default::default(),
            visible: vec![],
            draws: (0..FIRST_LAMP_VIEW + LAMP_SHADOWS * 6).map(|_| vec![]).collect(),
            clear: vec![],
            previous_vp: None,
            sun_tint: Vec3::ONE,
            ambient: None,
            lamps: Default::default(),
            camera: Camera { eye: vec3(0., 2., 6.), target: Vec3::ZERO, fov: 50., near: 0.1, far: 1000. },
            sun: vec3(0.5, 0.7, 0.4).normalize(),
            fog: 0.,
            exposure: 0.8,
            shadow_distance: 150.,
            ao_radius: 1.,
            motion_blur: 0.,
            focus: 10.,
            aperture: 0.,
            canvas,
            gl,
        })
    }

    /// Registra una malla y genera sus niveles de detalle. Triángulos en sentido antihorario.
    /// `uvs` solo hace falta para ponerle textura; la (0, 0) es la esquina superior izquierda de la imagen.
    #[wasm_bindgen(js_name = addMesh)]
    pub fn add_mesh(&mut self, positions: &[f32], normals: &[f32], indices: &[u32], uvs: Option<Vec<f32>>) -> Res<u32> {
        let uvs = uvs.unwrap_or_else(|| vec![0.; positions.len() / 3 * 2]);
        let geo = Geometry::new(positions, normals, indices, &uvs).map_err(JsError::new)?;
        let gl = &self.gl;
        let vao = gl.create_vertex_array().ok_or_else(lost)?;
        gl.bind_vertex_array(Some(&vao));
        for (slot, size, data) in [(0, 3, positions), (1, 3, normals), (3, 2, &uvs)] {
            gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&gl.create_buffer().ok_or_else(lost)?));
            gl.buffer_data_with_u8_array(Gl::ARRAY_BUFFER, bytes(data), Gl::STATIC_DRAW);
            gl.enable_vertex_attrib_array(slot);
            gl.vertex_attrib_pointer_with_i32(slot, size, Gl::FLOAT, false, 0, 0);
        }
        gl.bind_buffer(Gl::ELEMENT_ARRAY_BUFFER, Some(&gl.create_buffer().ok_or_else(lost)?));
        gl.buffer_data_with_u8_array(Gl::ELEMENT_ARRAY_BUFFER, bytes(&geo.indices), Gl::STATIC_DRAW);
        gl.enable_vertex_attrib_array(2);
        gl.vertex_attrib_divisor(2, 1);
        gl.bind_vertex_array(None);
        self.meshes.push(Mesh {
            geo,
            vao,
            instances: vec![],
            bounds: vec![],
            texture: None,
            dirty: true,
            map: None,
            blend: false,
            has_clear: false,
            has_glow: false,
            previous: None,
            uploaded: 0,
            moved: 0,
            reshuffled: false,
        });
        Ok(self.meshes.len() as u32 - 1)
    }

    /// Cubo de lado 1. La textura se repite en cada cara; con `faces`, la imagen es una tira de 6 cuadros:
    /// derecha, izquierda, arriba, abajo, frente (+Z) y atrás.
    #[wasm_bindgen(js_name = addCube)]
    pub fn add_cube(&mut self, faces: Option<bool>) -> Res<u32> {
        self.add_shape(scene::cube(faces.unwrap_or(false)))
    }

    /// Esfera de radio 1.
    #[wasm_bindgen(js_name = addSphere)]
    pub fn add_sphere(&mut self) -> Res<u32> {
        self.add_shape(scene::sphere())
    }

    /// Cuadrado vertical de lado 1, visible por los dos lados: dibujos, carteles, partículas.
    #[wasm_bindgen(js_name = addPlane)]
    pub fn add_plane(&mut self) -> Res<u32> {
        self.add_shape(scene::plane())
    }

    /// Pone una textura a todos los objetos de la malla; se multiplica por el color de cada uno.
    /// `pixelated` conserva los píxeles nítidos de cerca. Lo transparente de la imagen se recorta;
    /// con `translucent` se mezcla con lo de detrás (humo, cristal), a cambio de no proyectar sombra.
    #[wasm_bindgen(js_name = setTexture)]
    pub fn set_texture(
        &mut self,
        mesh: u32,
        #[wasm_bindgen(unchecked_param_type = "TexImageSource")] image: &JsValue,
        pixelated: Option<bool>,
        translucent: Option<bool>,
    ) -> Res<()> {
        if js_sys::Reflect::get(image, &"width".into()).is_ok_and(|w| w.as_f64() == Some(0.)) {
            return Err(JsError::new("la imagen está vacía o todavía no se ha cargado"));
        }
        let gl = self.gl.clone();
        let mesh = self.mesh(mesh)?;
        let map = mesh.map.take().or_else(|| gl.create_texture()).ok_or_else(lost)?;
        gl.bind_texture(Gl::TEXTURE_2D, Some(&map));
        gl.pixel_storei(Gl::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 1);
        // JavaScript elige la variante según el tipo real, así que sirve cualquier TexImageSource y no solo un canvas.
        let source = image.unchecked_ref::<HtmlCanvasElement>();
        let sent = gl.tex_image_2d_with_u32_and_u32_and_html_canvas_element(
            Gl::TEXTURE_2D, 0, Gl::RGBA8 as i32, Gl::RGBA, Gl::UNSIGNED_BYTE, source,
        );
        gl.pixel_storei(Gl::UNPACK_PREMULTIPLY_ALPHA_WEBGL, 0);
        sent.map_err(|_| JsError::new("eso no es una imagen que WebGL pueda leer"))?;
        gl.generate_mipmap(Gl::TEXTURE_2D);
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR_MIPMAP_LINEAR as i32);
        let near = if pixelated.unwrap_or(false) { Gl::NEAREST } else { Gl::LINEAR };
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MAG_FILTER, near as i32);
        if gl.get_extension("EXT_texture_filter_anisotropic").is_ok_and(|e| e.is_some()) {
            const TEXTURE_MAX_ANISOTROPY_EXT: u32 = 0x84FE;
            // Nitidez en suelos y paredes de refilón. Con píxeles nítidos se apaga: la GPU los suavizaría también de cerca.
            let level = if near == Gl::LINEAR { 8. } else { 1. };
            gl.tex_parameterf(Gl::TEXTURE_2D, TEXTURE_MAX_ANISOTROPY_EXT, level);
        }
        mesh.map = Some(map);
        mesh.blend = translucent.unwrap_or(false);
        mesh.dirty = true;
        Ok(())
    }

    /// Crea un objeto con su propio material PBR y devuelve su índice dentro de la malla. `color` es 0xRRGGBB
    /// y `opacity` va de 0 a 1 (1 si se omite).
    pub fn spawn(&mut self, mesh: u32, color: u32, metallic: f32, roughness: f32, emissive: f32, opacity: Option<f32>) -> Res<u32> {
        let mesh = self.mesh(mesh)?;
        mesh.instances.push(Instance {
            pos: [0.; 3],
            color: pack_color(color, opacity),
            rot: [0., 0., 0., 1.],
            scale: [1.; 3],
            material: pack_material(metallic, roughness, emissive),
        });
        mesh.dirty = true;
        Ok(mesh.instances.len() as u32 - 1)
    }

    /// Cambia el material de un objeto que ya existe.
    #[wasm_bindgen(js_name = setMaterial)]
    #[allow(clippy::too_many_arguments)]
    pub fn set_material(
        &mut self, mesh: u32, index: u32, color: u32, metallic: f32, roughness: f32, emissive: f32, opacity: Option<f32>,
    ) -> Res<()> {
        let mesh = self.mesh(mesh)?;
        let object = mesh.instances.get_mut(index as usize).ok_or_else(|| JsError::new("ese objeto no existe"))?;
        object.color = pack_color(color, opacity);
        object.material = pack_material(metallic, roughness, emissive);
        mesh.dirty = true;
        Ok(())
    }

    /// Quita un objeto. El último de la malla pasa a ocupar su índice.
    pub fn remove(&mut self, mesh: u32, index: u32) -> Res<()> {
        let mesh = self.mesh(mesh)?;
        if index as usize >= mesh.instances.len() {
            return Err(JsError::new("ese objeto no existe"));
        }
        mesh.instances.swap_remove(index as usize);
        mesh.dirty = true;
        mesh.reshuffled = true;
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

    /// Dirección hacia el sol. Cerca del horizonte, la luz y el cielo pasan a atardecer; muy por debajo, a noche.
    /// `color` y `intensity` tiñen y escalan su luz directa (blanco y 1 si se omiten).
    #[wasm_bindgen(js_name = setSun)]
    pub fn set_sun(&mut self, x: f32, y: f32, z: f32, color: Option<u32>, intensity: Option<f32>) {
        let sun = vec3(x, y, z).normalize_or(Vec3::Y);
        self.env_dirty |= sun != self.sun;
        self.sun = sun;
        self.sun_tint = linear(color.unwrap_or(0xffffff)) * intensity.unwrap_or(1.);
    }

    /// Luz ambiente propia, para interiores. Sin argumentos vuelve a ser la del cielo.
    #[wasm_bindgen(js_name = setAmbient)]
    pub fn set_ambient(&mut self, color: Option<u32>, intensity: Option<f32>) {
        self.ambient = color.map(|c| linear(c) * intensity.unwrap_or(1.));
    }

    /// Coloca una de las 16 lámparas (`slot` de 0 a 15). `range` es hasta dónde llega su luz; con intensidad 0 se apaga.
    /// Las 4 primeras encendidas proyectan sombras. Los objetos que emiten luz no las tapan: la bombilla va en el mismo punto.
    #[wasm_bindgen(js_name = setLamp)]
    #[allow(clippy::too_many_arguments)]
    pub fn set_lamp(&mut self, slot: u32, x: f32, y: f32, z: f32, color: u32, intensity: f32, range: f32) -> Res<()> {
        let lamp = self.lamps.get_mut(slot as usize).ok_or_else(|| JsError::new("solo hay 16 lámparas: de la 0 a la 15"))?;
        *lamp = Lamp { pos: vec3(x, y, z), color: linear(color) * intensity.max(0.), range: range.max(LAMP_NEAR * 2.) };
        Ok(())
    }

    /// Avisa de un corte de plano: el siguiente frame no se desenfoca por el salto de la cámara o de los objetos.
    pub fn cut(&mut self) {
        self.previous_vp = None;
        self.meshes.iter_mut().for_each(|m| m.reshuffled = true);
    }

    /// Objetos que la cámara dibujó en el último frame.
    #[wasm_bindgen(getter)]
    pub fn drawn(&self) -> u32 {
        self.draws[0].iter().chain(self.clear.iter().map(|c| &c.1)).map(|d| d.count as u32).sum()
    }

    /// Triángulos del último frame, sombras incluidas.
    #[wasm_bindgen(getter)]
    pub fn triangles(&self) -> f64 {
        let count = |d: &Draw| d.count as f64 * self.meshes[d.mesh].geo.lods[d.lod].count as f64 / 3.;
        self.draws.iter().flatten().chain(self.clear.iter().map(|c| &c.1)).map(count).sum()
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
        let mut views = vec![(0, View::new(vp, proj.y_axis.y * size.1 as f32 / 2., Some(eye), 0.), vp)];
        if shadows > near {
            for i in 0..3 {
                let slice = [splits[i].max(near), splits[i + 1].max(near)];
                let (m, r) = scene::cascade(inv_vp, near, far, slice, self.sun, SHADOW_SIZE as f32);
                cascades[i] = m;
                texels[i] = 2. * r / SHADOW_SIZE as f32;
                // El filtro de sombras mide unos 2,5 texels: un error menor que eso no se ve.
                views.push((1 + i, View::new(m, 0.4 / texels[i], None, 0.2), m));
            }
        }
        let lamps: Vec<Lamp> = self.lamps.iter().copied().filter(|l| l.color != Vec3::ZERO).collect();
        let casters = lamps.len().min(LAMP_SHADOWS);
        self.fit_lamp_shadows(casters)?;
        for (l, lamp) in lamps[..casters].iter().enumerate() {
            // Con la lámpara justo en la unión de dos bloques, sus vértices caen en w = 0 y hay GPUs que pierden
            // el triángulo al recortarlo. Un par de milímetros de desvío lo evitan sin que se note en la sombra.
            let from = lamp.pos + vec3(0.0013, 0.0017, 0.0011);
            let axes = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
            for (side, axis) in axes.into_iter().enumerate() {
                let up = if axis.y != 0. { Vec3::Z } else { Vec3::Y };
                let m = rh::proj::opengl::perspective(std::f32::consts::FRAC_PI_2, 1., LAMP_NEAR, lamp.range)
                    * rh::view::look_to_mat4(from, axis, up);
                let view = View::new(m, 0.4 * LAMP_SHADOW_SIZE as f32 / 2., Some(lamp.pos), 0.2);
                views.push((FIRST_LAMP_VIEW + l * 6 + side, view, m));
            }
        }
        self.cull(&views);

        let gl = &self.gl;
        gl.bind_buffer(Gl::ARRAY_BUFFER, Some(&self.ids));
        gl.buffer_data_with_u8_array(Gl::ARRAY_BUFFER, bytes(&self.visible), Gl::STREAM_DRAW);
        gl.enable(Gl::DEPTH_TEST);
        gl.depth_mask(true);

        // 1. Sombras del sol y de las lámparas
        gl.enable(Gl::POLYGON_OFFSET_FILL);
        gl.polygon_offset(1.5, 2.);
        for (slot, _, m) in &views[1..] {
            let (layers, layer, side) = match (&self.lamp_shadows, slot.checked_sub(FIRST_LAMP_VIEW)) {
                (Some(lamps), Some(layer)) => (lamps, layer, LAMP_SHADOW_SIZE),
                _ => (&self.sun_shadows, slot - 1, SHADOW_SIZE),
            };
            gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&layers.fbs[layer]));
            gl.viewport(0, 0, side, side);
            gl.clear(Gl::DEPTH_BUFFER_BIT);
            for (p, mapped) in [(&self.shadow_program, false), (&self.cutout_program, true)] {
                gl.use_program(Some(&p.raw));
                p.mat(gl, "u_vp", &m.to_cols_array());
                self.draw(p, self.only(*slot, mapped), |mesh| self.bind_map(p, mesh));
            }
        }
        gl.disable(Gl::POLYGON_OFFSET_FILL);

        // 2. Escena en HDR con MSAA; el cielo después, solo donde no hay nada delante, y encima lo translúcido
        let t = self.targets.as_ref().ok_or_else(lost)?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.msaa));
        gl.viewport(0, 0, size.0, size.1);
        gl.clear(Gl::DEPTH_BUFFER_BIT);
        let (lamp_places, lamp_colors): (Vec<_>, Vec<_>) =
            lamps.iter().map(|l| (l.pos.extend(l.range).to_array(), l.color.to_array())).unzip();
        let lamp_vps: Vec<_> = views.iter().filter(|v| v.0 >= FIRST_LAMP_VIEW).map(|v| v.2.to_cols_array()).collect();
        let ambient = self.ambient.map_or([0.; 4], |a| a.extend(1.).to_array());
        for (p, mapped) in [(&self.mesh_program, false), (&self.mapped_program, true)] {
            gl.use_program(Some(&p.raw));
            p.mat(gl, "u_vp", &vp.to_cols_array());
            p.mat(gl, "u_cascades", &cascades.map(|m| m.to_cols_array()).concat());
            p.v3(gl, "u_splits", if shadows > near { [splits[1], splits[2], splits[3]] } else { [0.; 3] });
            p.v3(gl, "u_texels", texels);
            p.v3(gl, "u_eye", eye);
            p.v3(gl, "u_forward", (target - eye).normalize());
            p.v3(gl, "u_sun", self.sun);
            p.v3(gl, "u_sun_tint", self.sun_tint);
            p.v4(gl, "u_ambient", &ambient);
            p.f(gl, "u_fog", self.fog);
            p.i(gl, "u_lamp_count", lamps.len() as i32);
            p.i(gl, "u_lamp_casters", casters as i32);
            if !lamps.is_empty() {
                p.v4(gl, "u_lamps", lamp_places.as_flattened());
                p.v3s(gl, "u_lamp_colors", lamp_colors.as_flattened());
                p.mat(gl, "u_lamp_vps", lamp_vps.as_flattened());
            }
            let lamp_map = self.lamp_shadows.as_ref().unwrap_or(&self.sun_shadows); // un sampler nunca puede quedar sin textura
            p.tex(gl, "u_shadow", 1, Gl::TEXTURE_2D_ARRAY, &self.sun_shadows.texture);
            p.tex(gl, "u_env", 2, Gl::TEXTURE_CUBE_MAP, &self.env);
            p.tex(gl, "u_lamp_shadow", 4, Gl::TEXTURE_2D_ARRAY, &lamp_map.texture);
            p.i(gl, "u_cutout", 1);
            if mapped {
                gl.enable(Gl::SAMPLE_ALPHA_TO_COVERAGE);
            }
            self.draw(p, self.only(0, mapped), |mesh| self.bind_map(p, mesh));
        }
        gl.disable(Gl::SAMPLE_ALPHA_TO_COVERAGE);

        gl.bind_vertex_array(None);
        gl.depth_mask(false);
        let p = &self.sky_program;
        gl.use_program(Some(&p.raw));
        p.mat(gl, "u_inv_vp", &inv_vp.to_cols_array());
        p.v3(gl, "u_eye", eye);
        p.v3(gl, "u_sun", self.sun);
        p.f(gl, "u_fog", self.fog);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);

        if !self.clear.is_empty() {
            let p = &self.mapped_program;
            gl.use_program(Some(&p.raw));
            p.i(gl, "u_cutout", 0);
            gl.enable(Gl::BLEND);
            gl.blend_func(Gl::SRC_ALPHA, Gl::ONE_MINUS_SRC_ALPHA);
            self.draw(p, self.clear.iter().map(|c| &c.1), |mesh| self.bind_map(p, mesh));
            gl.disable(Gl::BLEND);
            gl.bind_vertex_array(None);
        }
        gl.disable(Gl::DEPTH_TEST);
        gl.depth_mask(true);

        gl.bind_framebuffer(Gl::READ_FRAMEBUFFER, Some(&t.msaa));
        gl.bind_framebuffer(Gl::DRAW_FRAMEBUFFER, Some(&t.resolved));
        let (w, h) = size;
        let mask = Gl::COLOR_BUFFER_BIT | Gl::DEPTH_BUFFER_BIT;
        gl.blit_framebuffer(0, 0, w, h, 0, 0, w, h, mask, Gl::NEAREST);

        // 3. Oclusión ambiental a media resolución
        let lens = [1. / proj.x_axis.x, 1. / proj.y_axis.y, near, far];
        gl.viewport(0, 0, (w / 2).max(1), (h / 2).max(1));
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.ao_fb));
        let p = &self.ao_program;
        gl.use_program(Some(&p.raw));
        p.tex(gl, "u_depth", 0, Gl::TEXTURE_2D, &t.depth);
        p.v4(gl, "u_proj", &lens);
        p.f(gl, "u_radius", self.ao_radius.max(1e-3));
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);

        // 4. Desenfoque de fondo y de movimiento, si están activos
        let (mut color, mut ao) = (&t.color, &t.ao);
        if let Some(post) = t.post.as_ref().filter(|_| self.blurs()) {
            gl.viewport(0, 0, w, h);
            let mut next = 0;
            let mut stage = |p: &Program, uniforms: &dyn Fn()| {
                gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&post.color[next].fb));
                gl.use_program(Some(&p.raw));
                p.tex(gl, "u_color", 0, Gl::TEXTURE_2D, color);
                p.tex(gl, "u_depth", 1, Gl::TEXTURE_2D, &t.depth);
                p.v4(gl, "u_proj", &lens);
                uniforms();
                gl.draw_arrays(Gl::TRIANGLES, 0, 3);
                color = &post.color[next].texture;
                next = 1 - next;
            };
            let p = &self.ao_only_program;
            stage(p, &|| p.tex(gl, "u_ao", 2, Gl::TEXTURE_2D, &t.ao));
            ao = &self.white;

            if self.aperture > 0. {
                let p = &self.dof_program;
                let focus = self.focus.max(near);
                let scale = h as f32 * self.aperture * proj.y_axis.y / (4. * focus);
                stage(p, &|| p.v3(gl, "u_lens", [focus, scale, h as f32 / 36.]));
            }
            if self.motion_blur > 0. {
                self.draw_velocity(post, size, vp, inv_vp);
                gl.viewport(0, 0, w, h);
                let p = &self.motion_program;
                stage(p, &|| {
                    p.tex(gl, "u_velocity", 2, Gl::TEXTURE_2D, &post.velocity.texture);
                    p.tex(gl, "u_tiles", 3, Gl::TEXTURE_2D, &post.tiles.texture);
                    p.f(gl, "u_tile", post.tile as f32);
                });
            }
        }

        // 5. Brillo y composición final en el canvas
        gl.viewport(0, 0, (w / 2).max(1), (h / 2).max(1));
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&t.bloom_fb));
        let p = &self.bloom_program;
        gl.use_program(Some(&p.raw));
        p.tex(gl, "u_color", 0, Gl::TEXTURE_2D, color);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        gl.bind_texture(Gl::TEXTURE_2D, Some(&t.bloom));
        gl.generate_mipmap(Gl::TEXTURE_2D);

        gl.bind_framebuffer(Gl::FRAMEBUFFER, None);
        gl.viewport(0, 0, w, h);
        let p = &self.composite_program;
        gl.use_program(Some(&p.raw));
        p.tex(gl, "u_color", 0, Gl::TEXTURE_2D, color);
        p.tex(gl, "u_ao", 2, Gl::TEXTURE_2D, ao);
        p.tex(gl, "u_bloom", 3, Gl::TEXTURE_2D, &t.bloom);
        p.f(gl, "u_exposure", self.exposure);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        self.previous_vp = Some(vp);
        Ok(())
    }
}

impl Engine {
    fn add_shape(&mut self, (positions, normals, indices, uvs): scene::Shape) -> Res<u32> {
        self.add_mesh(&positions, &normals, &indices, Some(uvs))
    }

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
            self.previous_vp = None;
        }
        let blurs = self.blurs();
        if let Some(t) = self.targets.as_mut().filter(|t| blurs && t.post.is_none()) {
            t.post = Some(Post::new(&self.gl, size)?);
        }
        Ok(())
    }

    fn blurs(&self) -> bool {
        self.aperture > 0. || self.motion_blur > 0.
    }

    fn fit_lamp_shadows(&mut self, lamps: usize) -> Res<()> {
        if self.lamp_shadows.as_ref().map_or(0, |s| s.fbs.len()) < lamps * 6 {
            if let Some(old) = self.lamp_shadows.take() {
                old.delete(&self.gl);
            }
            self.lamp_shadows = Some(ShadowLayers::new(&self.gl, LAMP_SHADOW_SIZE, lamps as i32 * 6)?);
        }
        Ok(())
    }

    /// Cuánto se ha movido cada píxel desde el frame anterior, y el máximo por bloques.
    fn draw_velocity(&self, post: &Post, (w, h): (i32, i32), vp: Mat4, inv_vp: Mat4) {
        let gl = &self.gl;
        let previous = self.previous_vp.unwrap_or(vp).to_cols_array();
        let scale = [w as f32 / 2. * self.motion_blur, h as f32 / 2. * self.motion_blur, post.tile as f32];
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&post.velocity.fb));
        gl.enable(Gl::DEPTH_TEST);
        gl.clear(Gl::DEPTH_BUFFER_BIT);
        let p = &self.velocity_program;
        gl.use_program(Some(&p.raw));
        p.mat(gl, "u_vp", &vp.to_cols_array());
        p.mat(gl, "u_previous_vp", &previous);
        p.v3(gl, "u_scale", scale);
        self.draw(p, self.draws[0].iter(), |mesh| {
            if let Some((texture, _)) = mesh.previous.as_ref().filter(|_| mesh.moved > 0).or(mesh.texture.as_ref()) {
                p.tex(gl, "u_previous", 6, Gl::TEXTURE_2D, texture);
            }
            p.u(gl, "u_moved", mesh.moved);
        });
        gl.bind_vertex_array(None);
        let p = &self.velocity_sky_program;
        gl.use_program(Some(&p.raw));
        p.mat(gl, "u_inv_vp", &inv_vp.to_cols_array());
        p.mat(gl, "u_previous_vp", &previous);
        p.v3(gl, "u_eye", self.camera.eye);
        p.v3(gl, "u_scale", scale);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
        gl.disable(Gl::DEPTH_TEST);

        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&post.tiles.fb));
        gl.viewport(0, 0, (w + post.tile - 1) / post.tile, (h + post.tile - 1) / post.tile);
        let p = &self.tiles_program;
        gl.use_program(Some(&p.raw));
        p.tex(gl, "u_velocity", 0, Gl::TEXTURE_2D, &post.velocity.texture);
        p.f(gl, "u_tile", post.tile as f32);
        gl.draw_arrays(Gl::TRIANGLES, 0, 3);
    }

    fn upload_instances(&mut self) -> Res<()> {
        let gl = &self.gl;
        gl.active_texture(Gl::TEXTURE0);
        gl.bind_buffer(Gl::PIXEL_UNPACK_BUFFER, Some(&self.unpack));
        for mesh in &mut self.meshes {
            mesh.moved = 0;
            if !mesh.dirty {
                continue;
            }
            mesh.dirty = false;
            (mesh.has_clear, mesh.has_glow) = (mesh.blend, false);
            mesh.bounds.clear();
            mesh.bounds.extend(mesh.instances.iter().map(|i| {
                mesh.has_clear |= i.translucent();
                mesh.has_glow |= i.emissive();
                i.bounds(mesh.geo.radius)
            }));
            if mesh.instances.is_empty() {
                continue;
            }
            if self.motion_blur > 0. {
                std::mem::swap(&mut mesh.texture, &mut mesh.previous);
                mesh.moved = if mesh.reshuffled { 0 } else { mesh.uploaded };
            }
            mesh.reshuffled = false;
            mesh.uploaded = mesh.instances.len() as u32;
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

    fn cull(&mut self, views: &[(usize, View, Mat4)]) {
        self.visible.clear();
        self.clear.clear();
        self.draws.iter_mut().for_each(Vec::clear);
        for (slot, view, _) in views {
            for (m, mesh) in self.meshes.iter().enumerate() {
                view.cull(&mesh.bounds, &mesh.geo.lods, &mut self.scratch, &mut self.lists);
                let lamp = *slot >= FIRST_LAMP_VIEW;
                for (lod, list) in self.lists.iter_mut().enumerate().filter(|(_, l)| !l.is_empty()) {
                    // Lo translúcido se aparta: no da sombra y se dibuja aparte, ordenado. Lo que emite luz no tapa a las lámparas.
                    if mesh.has_clear || (lamp && mesh.has_glow) {
                        list.retain(|&i| {
                            let object = &mesh.instances[i as usize];
                            let clear = mesh.blend || object.translucent();
                            if clear && *slot == 0 {
                                let distance = self.camera.eye.distance_squared(object.pos.into());
                                self.clear.push((distance, Draw { mesh: m, lod, first: i as usize, count: 1 }));
                            }
                            !(clear || (lamp && object.emissive()))
                        });
                        if list.is_empty() {
                            continue;
                        }
                    }
                    self.draws[*slot].push(Draw { mesh: m, lod, first: self.visible.len(), count: list.len() });
                    self.visible.extend_from_slice(list);
                }
            }
        }
        // De lejos a cerca, juntando en una sola llamada los consecutivos de la misma malla.
        self.clear.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        for (_, d) in &mut self.clear {
            self.visible.push(d.first as u32);
            d.first = self.visible.len() - 1;
        }
        self.clear.dedup_by(|(_, d), (_, run)| {
            let same = (d.mesh, d.lod) == (run.mesh, run.lod);
            run.count += same as usize;
            same
        });
    }

    fn only(&self, slot: usize, mapped: bool) -> impl Iterator<Item = &Draw> {
        self.draws[slot].iter().filter(move |d| self.meshes[d.mesh].map.is_some() == mapped)
    }

    fn bind_map(&self, program: &Program, mesh: &Mesh) {
        program.tex(&self.gl, "u_map", 5, Gl::TEXTURE_2D, mesh.map.as_ref().unwrap_or(&self.white));
    }

    fn draw<'a>(&'a self, program: &Program, draws: impl Iterator<Item = &'a Draw>, bind: impl Fn(&Mesh)) {
        let gl = &self.gl;
        for d in draws {
            let mesh = &self.meshes[d.mesh];
            let Some((texture, _)) = &mesh.texture else { continue };
            let lod = mesh.geo.lods[d.lod];
            bind(mesh);
            program.tex(gl, "u_instances", 0, Gl::TEXTURE_2D, texture);
            gl.bind_vertex_array(Some(&mesh.vao));
            gl.vertex_attrib_i_pointer_with_i32(2, 1, Gl::UNSIGNED_INT, 0, d.first as i32 * 4);
            gl.draw_elements_instanced_with_i32(
                Gl::TRIANGLES, lod.count as i32, Gl::UNSIGNED_INT, lod.first as i32 * 4, d.count as i32,
            );
        }
    }
}

/// 0xRRGGBB en sRGB a color lineal.
fn linear(color: u32) -> Vec3 {
    vec3((color >> 16 & 255) as f32, (color >> 8 & 255) as f32, (color & 255) as f32).map(|c| (c / 255.).powf(2.2))
}

fn byte(v: f32) -> u32 {
    (v.clamp(0., 1.) * 255. + 0.5) as u32
}

fn pack_color(color: u32, opacity: Option<f32>) -> u32 {
    color & 0xffffff | byte(opacity.unwrap_or(1.)) << 24
}

fn pack_material(metallic: f32, roughness: f32, emissive: f32) -> u32 {
    byte(metallic) << 16 | byte(roughness) << 8 | byte(emissive)
}

fn bytes<T: Copy>(data: &[T]) -> &[u8] {
    // SAFETY: solo se usa con f32, u32 e `Instance`, que no tienen relleno.
    unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), size_of_val(data)) }
}
