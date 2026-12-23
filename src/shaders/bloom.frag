in vec2 v_uv;
uniform sampler2D u_color;
out vec4 o;
void main() {
  vec3 c = max(decode(texture(u_color, v_uv).rgb) - 2.5, 0.);
  o = vec4(c / (1. + max(c.r, max(c.g, c.b))), 1.);
}
