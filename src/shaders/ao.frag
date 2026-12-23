// Oclusión ambiental a media resolución. rg = profundidad lineal en 16 bits, b = oclusión.
uniform sampler2D u_depth;
uniform vec4 u_proj; // 1/P00, 1/P11, near, far
uniform float u_radius;
out vec4 o;

vec3 position(vec2 uv) {
  ivec2 size = textureSize(u_depth, 0), c = clamp(ivec2(uv * vec2(size)), ivec2(0), size - 1);
  uv = (vec2(c) + .5) / vec2(size); // el centro exacto del texel leído, o los planos rasantes se ocluyen solos
  float z = u_proj.z * u_proj.w / (u_proj.w - texelFetch(u_depth, c, 0).r * (u_proj.w - u_proj.z));
  return vec3((uv * 2. - 1.) * u_proj.xy * z, z);
}
vec3 shortest(vec3 a, vec3 b) { return abs(a.z) < abs(b.z) ? a : b; }

void main() {
  vec2 px = 1. / vec2(textureSize(u_depth, 0));
  vec2 here = (floor(gl_FragCoord.xy) * 2. + .5) * px;
  vec3 p = position(here);
  float depth = sqrt(clamp(p.z / u_proj.w, 0., 1.)) * 255.;
  float ao = 1.;
  if (p.z < u_proj.w * .99) {
    vec3 dx = shortest(position(here + vec2(px.x, 0.)) - p, p - position(here - vec2(px.x, 0.)));
    vec3 dy = shortest(position(here + vec2(0., px.y)) - p, p - position(here - vec2(0., px.y)));
    vec3 n = -normalize(cross(dx, dy));
    vec2 reach = min(u_radius / (u_proj.xy * p.z) * .5, vec2(.12));
    ivec2 c = ivec2(gl_FragCoord.xy) & 3; // patrón 4×4: el desenfoque 4×4 del compuesto lo cancela exacto
    float spin = float((c.x * 5 + c.y * 9 + c.x * c.y * 2) & 15) / 16. * 6.2832;
    float sum = 0.;
    for (int i = 0; i < 12; i++) {
      float a = float(i) * 2.39996 + spin;
      vec2 uv = here + vec2(cos(a), sin(a)) * sqrt((float(i) + .5) / 12.) * reach;
      if (uv != clamp(uv, 0., 1.)) continue; // fuera de pantalla no sabemos qué hay
      vec3 v = position(uv) - p;
      float vv = dot(v, v);
      float fall = max(1. - vv / (u_radius * u_radius), 0.);
      sum += fall * max(dot(v, n) / sqrt(vv + 1e-6) - .08, 0.);
    }
    ao = clamp(1. - sum / 12. * 2.4, 0., 1.);
  }
  o = vec4(floor(depth) / 255., fract(depth), ao, 1.);
}
