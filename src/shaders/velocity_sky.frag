in vec2 v_uv;
uniform mat4 u_inv_vp;
uniform mat4 u_previous_vp;
uniform vec3 u_eye;
void main() {
  vec4 now = vec4(v_uv * 2. - 1., 1., 1.), p = u_inv_vp * now;
  write_velocity(now, u_previous_vp * vec4(p.xyz / p.w - u_eye, 0.));
}
