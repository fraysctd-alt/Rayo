precision highp sampler2DArrayShadow;
uniform samplerCube u_env;
in vec3 v_pos;
in vec3 v_normal;
flat in vec3 v_color;
flat in vec3 v_material;
uniform sampler2DArrayShadow u_shadow;
uniform mat4 u_cascades[3];
uniform vec3 u_splits;
uniform vec3 u_texels;
uniform vec3 u_eye;
uniform vec3 u_forward;
uniform vec3 u_sun;
uniform float u_fog;
out vec4 o_color;

const float PI = 3.14159265;

float shadow_at(int i, vec3 n) {
  vec3 p = v_pos + n * u_texels[i] * 1.6;
  vec3 q = (u_cascades[i] * vec4(p, 1.)).xyz * .5 + .5;
  float sum = 0.;
  for (int k = 0; k < 16; k++) { // disco de Vogel: 16 muestras con filtro bilineal por hardware
    float a = float(k) * 2.39996;
    vec2 o = vec2(cos(a), sin(a)) * sqrt((float(k) + .5) / 16.) * 2.6 / float(textureSize(u_shadow, 0).x);
    sum += texture(u_shadow, vec4(q.xy + o, float(i), q.z));
  }
  return sum / 16.;
}

float shadow(vec3 n, float depth) {
  if (depth > u_splits.z) return 1.;
  int i = depth < u_splits.x ? 0 : depth < u_splits.y ? 1 : 2;
  float s = shadow_at(i, n);
  float fade = smoothstep(u_splits[i] * .85, u_splits[i], depth); // funde con la cascada siguiente
  if (fade > 0.) s = mix(s, i < 2 ? shadow_at(i + 1, n) : 1., fade);
  return s;
}

void main() {
  vec3 n = normalize(v_normal);
  vec3 to_eye = u_eye - v_pos;
  float dist = length(to_eye);
  vec3 v = to_eye / dist;
  float metal = v_material.x;

  // Antialiasing especular: ensancha el lóbulo donde la normal cambia dentro de un píxel.
  vec3 dx = dFdx(n), dy = dFdy(n);
  float a = max(v_material.y * v_material.y, .002);
  float a2 = clamp(a * a + min(.5 * (dot(dx, dx) + dot(dy, dy)), .18), 0., 1.);
  float rough = sqrt(sqrt(a2));

  float nv = max(dot(n, v), 1e-3);
  float nl = max(dot(n, u_sun), 0.);
  vec3 f0 = mix(vec3(.04), v_color, metal);
  vec3 albedo = v_color * (1. - metal);

  // Aproximación de Karis al BRDF de entorno, con compensación de energía por rebotes múltiples.
  vec4 r4 = rough * vec4(-1., -.0275, -.572, .022) + vec4(1., .0425, 1.04, -.04);
  float a004 = min(r4.x * r4.x, exp2(-9.28 * nv)) * r4.x + r4.y;
  vec2 ab = vec2(-1.04, 1.04) * a004 + r4.zw;
  vec3 energy = 1. + f0 * (1. / max(ab.x + ab.y, .1) - 1.);

  vec3 color = vec3(0.);
  if (nl > 0.) {
    vec3 h = normalize(v + u_sun);
    float nh = max(dot(n, h), 0.), vh = max(dot(v, h), 0.);
    float d = nh * nh * (a2 - 1.) + 1.;
    float ggx = a2 / (PI * d * d);
    float vis = .5 / (nl * sqrt(nv * nv * (1. - a2) + a2) + nv * sqrt(nl * nl * (1. - a2) + a2));
    vec3 f = f0 + (1. - f0) * pow(1. - vh, 5.);
    vec3 lit = (1. - f) * albedo / PI + f * ggx * vis * energy;
    color = lit * sun_color(u_sun) * nl * shadow(n, dot(-to_eye, u_forward));
  }
  color += albedo * sky(n, 1., u_sun);
  vec3 r = reflect(-v, n);
  vec3 mirror = decode(textureLod(u_env, r, rough * 6.).rgb);
  color += (f0 * ab.x + ab.y) * energy * mix(mirror, sky(r, 1., u_sun), smoothstep(.6, 1., rough));
  color += v_color * v_material.z * 16.;

  color = mix(haze(-v, u_sun), color, exp(-dist * u_fog));
  o_color = vec4(encode(color), 1.);
}
