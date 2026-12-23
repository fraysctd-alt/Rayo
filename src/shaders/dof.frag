// Desenfoque de fondo: cada píxel recoge los discos de luz de sus vecinos.
in vec2 v_uv;
uniform sampler2D u_color;
uniform sampler2D u_depth;
uniform vec4 u_proj;
uniform vec3 u_lens; // distancia de enfoque, escala del disco en píxeles, radio máximo
out vec4 o;

float blur(float z) { return min(u_lens.y * abs(z - u_lens.x) / z, u_lens.z); }

void main() {
  vec2 px = 1. / vec2(textureSize(u_color, 0));
  float z = linear_depth(textureLod(u_depth, v_uv, 0.).r, u_proj), own = blur(z);
  float spin = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715)))) * 6.2832;
  vec3 sum = decode(textureLod(u_color, v_uv, 0.).rgb);
  float count = 1.;
  for (int i = 0; i < 128; i++) {
    float r = sqrt((float(i) + .5) / 128.) * u_lens.z, a = float(i) * 2.39996 + spin;
    vec2 uv = v_uv + vec2(cos(a), sin(a)) * r * px;
    float zs = linear_depth(textureLod(u_depth, uv, 0.).r, u_proj), size = blur(zs);
    if (zs > z) size = min(size, own * 2.); // lo de detrás no se derrama sobre lo enfocado de delante
    sum += mix(sum / count, decode(textureLod(u_color, uv, 0.).rgb), smoothstep(r - 1., r + 1., size));
    count++;
  }
  o = vec4(encode(sum / count), 1.);
}
