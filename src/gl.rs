//! Capa mínima sobre WebGL2: programas, texturas y destinos de render.
use std::collections::HashMap;
use wasm_bindgen::{JsCast, JsError};
use web_sys::{
    WebGl2RenderingContext as Gl, WebGlFramebuffer, WebGlProgram, WebGlRenderbuffer, WebGlTexture, WebGlUniformLocation,
};

type Res<T> = Result<T, JsError>;

pub fn lost() -> JsError {
    JsError::new("WebGL no pudo crear un recurso (¿contexto perdido o sin memoria?)")
}

pub struct Program {
    pub raw: WebGlProgram,
    uniforms: HashMap<String, WebGlUniformLocation>,
}

impl Program {
    /// `defines` se antepone a los dos shaders para compilar variantes del mismo código.
    pub fn new(gl: &Gl, defines: &str, vert: &str, frag: &str) -> Res<Self> {
        let raw = gl.create_program().ok_or_else(lost)?;
        for (kind, src) in [(Gl::VERTEX_SHADER, vert), (Gl::FRAGMENT_SHADER, frag)] {
            let shader = gl.create_shader(kind).ok_or_else(lost)?;
            gl.shader_source(&shader, &format!("{}{defines}{src}", include_str!("shaders/common.glsl")));
            gl.compile_shader(&shader);
            if !gl.get_shader_parameter(&shader, Gl::COMPILE_STATUS).is_truthy() {
                return Err(JsError::new(&gl.get_shader_info_log(&shader).unwrap_or_default()));
            }
            gl.attach_shader(&raw, &shader);
        }
        gl.link_program(&raw);
        if !gl.get_program_parameter(&raw, Gl::LINK_STATUS).is_truthy() {
            return Err(JsError::new(&gl.get_program_info_log(&raw).unwrap_or_default()));
        }
        let count = gl.get_program_parameter(&raw, Gl::ACTIVE_UNIFORMS).as_f64().unwrap_or(0.) as u32;
        let uniforms = (0..count)
            .filter_map(|i| {
                let name = gl.get_active_uniform(&raw, i)?.name();
                let loc = gl.get_uniform_location(&raw, &name)?;
                Some((name.trim_end_matches("[0]").to_string(), loc))
            })
            .collect();
        Ok(Self { raw, uniforms })
    }
    pub fn mat(&self, gl: &Gl, name: &str, m: &[f32]) {
        gl.uniform_matrix4fv_with_f32_array(self.uniforms.get(name), false, m);
    }
    pub fn v3(&self, gl: &Gl, name: &str, v: impl Into<[f32; 3]>) {
        gl.uniform3fv_with_f32_array(self.uniforms.get(name), &v.into());
    }
    pub fn v3s(&self, gl: &Gl, name: &str, v: &[f32]) {
        gl.uniform3fv_with_f32_array(self.uniforms.get(name), v);
    }
    pub fn v4(&self, gl: &Gl, name: &str, v: &[f32]) {
        gl.uniform4fv_with_f32_array(self.uniforms.get(name), v);
    }
    pub fn i(&self, gl: &Gl, name: &str, v: i32) {
        gl.uniform1i(self.uniforms.get(name), v);
    }
    pub fn u(&self, gl: &Gl, name: &str, v: u32) {
        gl.uniform1ui(self.uniforms.get(name), v);
    }
    pub fn f(&self, gl: &Gl, name: &str, v: f32) {
        gl.uniform1f(self.uniforms.get(name), v);
    }
    /// Enlaza una textura a una unidad y al sampler `name`.
    pub fn tex(&self, gl: &Gl, name: &str, unit: u32, target: u32, texture: &WebGlTexture) {
        gl.active_texture(Gl::TEXTURE0 + unit);
        gl.bind_texture(target, Some(texture));
        gl.uniform1i(self.uniforms.get(name), unit as i32);
    }
}

pub fn texture(gl: &Gl, format: u32, w: i32, h: i32, levels: i32, filter: u32) -> Res<WebGlTexture> {
    let t = gl.create_texture().ok_or_else(lost)?;
    gl.bind_texture(Gl::TEXTURE_2D, Some(&t));
    gl.tex_storage_2d(Gl::TEXTURE_2D, levels, format, w, h);
    params(gl, Gl::TEXTURE_2D, filter);
    if levels > 1 {
        gl.tex_parameteri(Gl::TEXTURE_2D, Gl::TEXTURE_MIN_FILTER, Gl::LINEAR_MIPMAP_NEAREST as i32);
    }
    Ok(t)
}

pub fn params(gl: &Gl, target: u32, filter: u32) {
    for (k, v) in [
        (Gl::TEXTURE_MIN_FILTER, filter),
        (Gl::TEXTURE_MAG_FILTER, filter),
        (Gl::TEXTURE_WRAP_S, Gl::CLAMP_TO_EDGE),
        (Gl::TEXTURE_WRAP_T, Gl::CLAMP_TO_EDGE),
    ] {
        gl.tex_parameteri(target, k, v as i32);
    }
}

/// Capas de profundidad para sombras, con un framebuffer por capa.
pub struct ShadowLayers {
    pub texture: WebGlTexture,
    pub fbs: Vec<WebGlFramebuffer>,
}

impl ShadowLayers {
    pub fn new(gl: &Gl, size: i32, layers: i32) -> Res<Self> {
        let texture = gl.create_texture().ok_or_else(lost)?;
        gl.bind_texture(Gl::TEXTURE_2D_ARRAY, Some(&texture));
        gl.tex_storage_3d(Gl::TEXTURE_2D_ARRAY, 1, Gl::DEPTH_COMPONENT24, size, size, layers);
        params(gl, Gl::TEXTURE_2D_ARRAY, Gl::LINEAR);
        gl.tex_parameteri(Gl::TEXTURE_2D_ARRAY, Gl::TEXTURE_COMPARE_MODE, Gl::COMPARE_REF_TO_TEXTURE as i32);
        let fbs = (0..layers)
            .map(|layer| {
                let fb = gl.create_framebuffer().ok_or_else(lost)?;
                gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&fb));
                gl.framebuffer_texture_layer(Gl::FRAMEBUFFER, Gl::DEPTH_ATTACHMENT, Some(&texture), 0, layer);
                Ok(fb)
            })
            .collect::<Res<_>>()?;
        Ok(Self { texture, fbs })
    }

    pub fn delete(&self, gl: &Gl) {
        gl.delete_texture(Some(&self.texture));
        self.fbs.iter().for_each(|f| gl.delete_framebuffer(Some(f)));
    }
}

/// Un color con su framebuffer.
pub struct Layer {
    pub texture: WebGlTexture,
    pub fb: WebGlFramebuffer,
}

impl Layer {
    fn new(gl: &Gl, w: i32, h: i32, filter: u32) -> Res<Self> {
        let texture = texture(gl, Gl::RGB10_A2, w, h, 1, filter)?;
        let fb = gl.create_framebuffer().ok_or_else(lost)?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&fb));
        gl.framebuffer_texture_2d(Gl::FRAMEBUFFER, Gl::COLOR_ATTACHMENT0, Gl::TEXTURE_2D, Some(&texture), 0);
        Ok(Self { texture, fb })
    }
}

/// Destinos de los desenfoques. Solo existen si se usan.
pub struct Post {
    pub color: [Layer; 2],
    pub velocity: Layer,
    velocity_depth: WebGlRenderbuffer,
    pub tiles: Layer,
    /// Lado del bloque en píxeles, y también el desenfoque de movimiento más largo.
    pub tile: i32,
}

impl Post {
    pub fn new(gl: &Gl, (w, h): (i32, i32)) -> Res<Self> {
        let tile = (h / 27).max(8);
        let color = [Layer::new(gl, w, h, Gl::LINEAR)?, Layer::new(gl, w, h, Gl::LINEAR)?];
        let tiles = Layer::new(gl, (w + tile - 1) / tile, (h + tile - 1) / tile, Gl::NEAREST)?;
        let velocity = Layer::new(gl, w, h, Gl::NEAREST)?;
        let velocity_depth = gl.create_renderbuffer().ok_or_else(lost)?;
        gl.bind_renderbuffer(Gl::RENDERBUFFER, Some(&velocity_depth));
        gl.renderbuffer_storage(Gl::RENDERBUFFER, Gl::DEPTH_COMPONENT24, w, h);
        gl.framebuffer_renderbuffer(Gl::FRAMEBUFFER, Gl::DEPTH_ATTACHMENT, Gl::RENDERBUFFER, Some(&velocity_depth));
        Ok(Self { color, velocity, velocity_depth, tiles, tile })
    }

    fn delete(&self, gl: &Gl) {
        for layer in [&self.color[0], &self.color[1], &self.velocity, &self.tiles] {
            gl.delete_texture(Some(&layer.texture));
            gl.delete_framebuffer(Some(&layer.fb));
        }
        gl.delete_renderbuffer(Some(&self.velocity_depth));
    }
}

/// Todo lo que depende del tamaño del canvas.
pub struct Targets {
    pub size: (i32, i32),
    pub msaa: WebGlFramebuffer,
    msaa_buffers: [WebGlRenderbuffer; 2],
    pub resolved: WebGlFramebuffer,
    pub color: WebGlTexture,
    pub depth: WebGlTexture,
    pub ao_fb: WebGlFramebuffer,
    pub ao: WebGlTexture,
    pub bloom_fb: WebGlFramebuffer,
    pub bloom: WebGlTexture,
    pub post: Option<Post>,
}

impl Targets {
    pub fn new(gl: &Gl, w: i32, h: i32) -> Res<Self> {
        let samples = gl.get_parameter(Gl::MAX_SAMPLES).ok().and_then(|v| v.as_f64()).unwrap_or(4.).min(4.) as i32;
        let fb = || gl.create_framebuffer().ok_or_else(lost);
        let attach = |fb: &WebGlFramebuffer, point: u32, t: &WebGlTexture| {
            gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(fb));
            gl.framebuffer_texture_2d(Gl::FRAMEBUFFER, point, Gl::TEXTURE_2D, Some(t), 0);
        };
        let msaa = fb()?;
        gl.bind_framebuffer(Gl::FRAMEBUFFER, Some(&msaa));
        let buffer = |format: u32, point: u32| {
            let rb = gl.create_renderbuffer().ok_or_else(lost)?;
            gl.bind_renderbuffer(Gl::RENDERBUFFER, Some(&rb));
            gl.renderbuffer_storage_multisample(Gl::RENDERBUFFER, samples, format, w, h);
            gl.framebuffer_renderbuffer(Gl::FRAMEBUFFER, point, Gl::RENDERBUFFER, Some(&rb));
            Ok::<_, JsError>(rb)
        };
        let msaa_buffers =
            [buffer(Gl::RGB10_A2, Gl::COLOR_ATTACHMENT0)?, buffer(Gl::DEPTH_COMPONENT24, Gl::DEPTH_ATTACHMENT)?];

        let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
        let levels = (32 - (hw.max(hh) as u32).leading_zeros()).min(6) as i32;
        let color = texture(gl, Gl::RGB10_A2, w, h, 1, Gl::LINEAR)?;
        let depth = texture(gl, Gl::DEPTH_COMPONENT24, w, h, 1, Gl::NEAREST)?;
        let ao = texture(gl, Gl::RGBA8, hw, hh, 1, Gl::NEAREST)?;
        let bloom = texture(gl, Gl::RGB10_A2, hw, hh, levels, Gl::LINEAR)?;
        let (resolved, ao_fb, bloom_fb) = (fb()?, fb()?, fb()?);
        attach(&resolved, Gl::COLOR_ATTACHMENT0, &color);
        attach(&resolved, Gl::DEPTH_ATTACHMENT, &depth);
        attach(&ao_fb, Gl::COLOR_ATTACHMENT0, &ao);
        attach(&bloom_fb, Gl::COLOR_ATTACHMENT0, &bloom);
        Ok(Self { size: (w, h), msaa, msaa_buffers, resolved, color, depth, ao_fb, ao, bloom_fb, bloom, post: None })
    }

    pub fn delete(&self, gl: &Gl) {
        [&self.msaa, &self.resolved, &self.ao_fb, &self.bloom_fb].iter().for_each(|f| gl.delete_framebuffer(Some(f)));
        [&self.color, &self.depth, &self.ao, &self.bloom].iter().for_each(|t| gl.delete_texture(Some(t)));
        self.msaa_buffers.iter().for_each(|b| gl.delete_renderbuffer(Some(b)));
        if let Some(post) = &self.post {
            post.delete(gl);
        }
    }
}

pub fn context(canvas: &web_sys::HtmlCanvasElement) -> Res<Gl> {
    let attrs = web_sys::WebGlContextAttributes::new();
    attrs.set_alpha(false);
    attrs.set_antialias(false); // el MSAA va en nuestro propio destino HDR
    attrs.set_depth(false);
    attrs.set_power_preference(web_sys::WebGlPowerPreference::HighPerformance);
    canvas
        .get_context_with_context_options("webgl2", &attrs)
        .ok()
        .flatten()
        .and_then(|c| c.dyn_into().ok())
        .ok_or_else(|| JsError::new("Este navegador o GPU no ofrece WebGL2"))
}
