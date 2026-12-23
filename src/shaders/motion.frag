// Desenfoque de movimiento por reconstrucción (McGuire et al., 2012).
uniform sampler2D u_color;
uniform sampler2D u_depth;
uniform sampler2D u_velocity;
uniform sampler2D u_tiles;
uniform vec4 u_proj;
uniform float u_tile; // tamaño del bloque y a la vez recorrido máximo, en píxeles
out vec4 o;

vec2 velocity(sampler2D t, ivec2 c) { return (texelFetch(t, c, 0).rg * 2. - 1.) * u_tile; }
float cone(float d, float reach) { return clamp(1. - d / max(reach, .5), 0., 1.); }
float cylinder(float d, float reach) { return 1. - smoothstep(.95 * reach, 1.05 * reach + .01, d); }

void main() {
  ivec2 at = ivec2(gl_FragCoord.xy), top = textureSize(u_color, 0) - 1, tiles = textureSize(u_tiles, 0) - 1;
  vec2 path = vec2(0.);
  for (int y = -1; y < 2; y++) for (int x = -1; x < 2; x++) {
    vec2 v = velocity(u_tiles, clamp(at / int(u_tile) + ivec2(x, y), ivec2(0), tiles));
    if (dot(v, v) > dot(path, path)) path = v;
  }
  o = texelFetch(u_color, at, 0);
  float span = length(path);
  if (span < 1.) return;

  float z = linear_depth(texelFetch(u_depth, at, 0).r, u_proj), own = length(velocity(u_velocity, at)) * .5;
  float jitter = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715))));
  float weights = 1. / max(own, 1.);
  vec3 sum = decode(o.rgb) * weights;
  for (int i = 0; i < 20; i++) {
    float t = (float(i) + jitter) / 20. - .5, d = abs(t) * span;
    ivec2 c = clamp(ivec2(gl_FragCoord.xy + path * t), ivec2(0), top);
    float zs = linear_depth(texelFetch(u_depth, c, 0).r, u_proj), other = length(velocity(u_velocity, c)) * .5;
    float soft = z * .02 + .01;
    float front = clamp(1. + (z - zs) / soft, 0., 1.), back = clamp(1. + (zs - z) / soft, 0., 1.);
    float w = front * cone(d, other) + back * cone(d, own) + 2. * cylinder(d, other) * cylinder(d, own);
    sum += decode(texelFetch(u_color, c, 0).rgb) * w;
    weights += w;
  }
  o = vec4(encode(sum / weights), 1.);
}
