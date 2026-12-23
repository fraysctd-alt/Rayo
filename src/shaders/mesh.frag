precision highp sampler2DArrayShadow;
in vec3 v_pos;
in vec3 v_normal;
flat in vec4 v_color;
flat in vec3 v_material;
uniform samplerCube u_env;
uniform sampler2DArrayShadow u_shadow;
uniform mat4 u_cascades[3];
uniform vec3 u_splits;
uniform vec3 u_texels;
uniform vec3 u_eye;
uniform vec3 u_forward;
uniform vec3 u_sun;
uniform vec3 u_sun_tint;
uniform vec4 u_ambient; // rgb propio si w = 1; con w = 0 la luz ambiente es la del cielo
uniform float u_fog;
uniform int u_lamp_count;
uniform vec4 u_lamps[16]; // posición y alcance
uniform vec3 u_lamp_colors[16];
uniform int u_lamp_casters; // las primeras lámparas proyectan sombra: 6 capas por lámpara
uniform mat4 u_lamp_vps[24];
uniform sampler2DArrayShadow u_lamp_shadow;
#ifdef MAPPED
uniform bool u_cutout;
#endif
out vec4 o_color;

const float PI = 3.14159265;

// Disco de Vogel: 16 muestras con filtro bilineal por hardware.
float soft_shadow(sampler2DArrayShadow map, vec3 q, int layer, float radius) {
  float sum = 0., size = float(textureSize(map, 0).x);
  for (int k = 0; k < 16; k++) {
    float a = float(k) * 2.39996;
    sum += texture(map, vec4(q.xy + vec2(cos(a), sin(a)) * sqrt((float(k) + .5) / 16.) * radius / size, float(layer), q.z));
  }
  return sum / 16.;
}

float cascade_shadow(int i, vec3 n) {
  return soft_shadow(u_shadow, (u_cascades[i] * vec4(v_pos + n * u_texels[i] * 1.6, 1.)).xyz * .5 + .5, i, 2.6);
}

float sun_shadow(vec3 n, float depth) {
  if (depth > u_splits.z) return 1.;
  int i = depth < u_splits.x ? 0 : depth < u_splits.y ? 1 : 2;
  float s = cascade_shadow(i, n);
  float fade = smoothstep(u_splits[i] * .85, u_splits[i], depth); // funde con la cascada siguiente
  if (fade > 0.) s = mix(s, i < 2 ? cascade_shadow(i + 1, n) : 1., fade);
  return s;
}

float lamp_shadow(int i, vec3 n, float dist) {
  vec3 p = v_pos + n * dist * 6. / float(textureSize(u_lamp_shadow, 0).x);
  vec3 d = p - u_lamps[i].xyz, a = abs(d);
  int axis = a.x > a.y && a.x > a.z ? 0 : a.y > a.z ? 1 : 2;
  int layer = i * 6 + axis * 2 + (d[axis] < 0. ? 1 : 0);
  vec4 c = u_lamp_vps[layer] * vec4(p, 1.);
  return soft_shadow(u_lamp_shadow, c.xyz / c.w * .5 + .5, layer, 4.);
}

struct Surface { vec3 n, v, f0, albedo, energy; float a2, nv; };

// Luz reflejada hacia la cámara desde la dirección `l`, por unidad de luz recibida.
vec3 reflected(Surface s, vec3 l, float nl) {
  vec3 h = normalize(s.v + l);
  float nh = max(dot(s.n, h), 0.), vh = max(dot(s.v, h), 0.);
  float d = nh * nh * (s.a2 - 1.) + 1.;
  float ggx = s.a2 / (PI * d * d);
  float vis = .5 / (nl * sqrt(s.nv * s.nv * (1. - s.a2) + s.a2) + s.nv * sqrt(nl * nl * (1. - s.a2) + s.a2));
  vec3 f = s.f0 + (1. - s.f0) * pow(1. - vh, 5.);
  return ((1. - f) * s.albedo / PI + f * ggx * vis * s.energy) * nl;
}

float facing(vec3 n, vec3 l) {
  float d = dot(n, l);
#ifdef MAPPED
  if (!u_cutout) d = abs(d); // humo y cristal son finos: la luz de detrás también los ilumina
#endif
  return d;
}

vec3 ambient(vec3 d) { return u_ambient.w > 0. ? u_ambient.rgb * (.85 + .3 * d.y) : sky(d, 1., u_sun); }

void main() {
  vec4 base = v_color;
#ifdef MAPPED
  base *= map_color();
  if (u_cutout) base.a = clamp((base.a - .5) / max(fwidth(base.a), 1e-4) + .5, 0., 1.); // borde nítido, suavizado por MSAA
  if (base.a <= 0.) discard;
#endif
  vec3 to_eye = u_eye - v_pos;
  float dist = length(to_eye), metal = v_material.x;
  Surface s;
  s.n = normalize(v_normal);
  s.v = to_eye / dist;
  s.nv = max(dot(s.n, s.v), 1e-3);
  s.f0 = mix(vec3(.04), base.rgb, metal);
  s.albedo = base.rgb * (1. - metal);

  // Antialiasing especular: ensancha el lóbulo donde la normal cambia dentro de un píxel.
  vec3 dx = dFdx(s.n), dy = dFdy(s.n);
  float a = max(v_material.y * v_material.y, .002);
  s.a2 = clamp(a * a + min(.5 * (dot(dx, dx) + dot(dy, dy)), .18), 0., 1.);
  float rough = sqrt(sqrt(s.a2));

  // Aproximación de Karis al BRDF de entorno, con compensación de energía por rebotes múltiples.
  vec4 r4 = rough * vec4(-1., -.0275, -.572, .022) + vec4(1., .0425, 1.04, -.04);
  float a004 = min(r4.x * r4.x, exp2(-9.28 * s.nv)) * r4.x + r4.y;
  vec2 ab = vec2(-1.04, 1.04) * a004 + r4.zw;
  s.energy = 1. + s.f0 * (1. / max(ab.x + ab.y, .1) - 1.);

  vec3 color = vec3(0.);
  float nl = facing(s.n, u_sun);
  if (nl > 0.) color = reflected(s, u_sun, nl) * sun_color(u_sun) * u_sun_tint * sun_shadow(s.n, dot(-to_eye, u_forward));

  for (int i = 0; i < u_lamp_count; i++) {
    vec3 l = u_lamps[i].xyz - v_pos;
    float d = length(l), reach = d / u_lamps[i].w;
    l /= max(d, 1e-4);
    float lamp_nl = facing(s.n, l);
    if (lamp_nl <= 0. || reach >= 1.) continue;
    float window = 1. - reach * reach * reach * reach; // cae con el cuadrado de la distancia y llega a cero justo en su alcance
    vec3 light = u_lamp_colors[i] * window * window / max(d * d, .01);
    color += reflected(s, l, lamp_nl) * light * (i < u_lamp_casters ? lamp_shadow(i, s.n, d) : 1.);
  }

  vec3 r = reflect(-s.v, s.n);
  vec3 mirror = u_ambient.w > 0. ? ambient(r)
    : mix(decode(textureLod(u_env, r, rough * 6.).rgb), sky(r, 1., u_sun), smoothstep(.6, 1., rough));
  color += s.albedo * ambient(s.n);
  color += (s.f0 * ab.x + ab.y) * s.energy * mirror;
  color += base.rgb * v_material.z * 16.;

  color = mix(haze(-s.v, u_sun), color, exp(-dist * u_fog));
  o_color = vec4(encode(color), base.a);
}
