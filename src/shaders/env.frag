// Una cara del cubemap de reflejos. Solo se redibuja cuando se mueve el sol.
in vec2 v_uv;
uniform mat4 u_face;
uniform vec3 u_sun;
out vec4 o_color;
void main() {
  o_color = vec4(encode(cloudy_sky(normalize(mat3(u_face) * vec3(v_uv * 2. - 1., 1.)), u_sun)), 1.);
}
