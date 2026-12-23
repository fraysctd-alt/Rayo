// El movimiento más largo de cada bloque de píxeles.
uniform sampler2D u_velocity;
uniform float u_tile;
out vec4 o;
void main() {
  int size = int(u_tile);
  ivec2 from = ivec2(gl_FragCoord.xy) * size, top = textureSize(u_velocity, 0) - 1;
  vec2 longest = vec2(.5);
  float best = 0.;
  for (int y = 0; y < size; y += 2) for (int x = 0; x < size; x += 2) {
    vec2 e = texelFetch(u_velocity, min(from + ivec2(x, y), top), 0).rg, v = e - .5;
    if (dot(v, v) > best) { best = dot(v, v); longest = e; }
  }
  o = vec4(longest, 0., 1.);
}
