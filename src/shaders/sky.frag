in vec2 v_uv;
uniform mat4 u_inv_vp;
uniform vec3 u_eye;
uniform vec3 u_sun;
uniform float u_fog;
out vec4 o_color;
void main() {
  vec4 p = u_inv_vp * vec4(v_uv * 2. - 1., 1., 1.);
  vec3 d = normalize(p.xyz / p.w - u_eye);
  float disc = smoothstep(.99985, .99995, dot(d, u_sun)) * step(0., d.y);
  vec3 c = cloudy_sky(d, u_sun) + sun_color(u_sun) * disc * 12.;
  if (u_fog > 0.) c = mix(c, haze(d, u_sun), smoothstep(.06, .0, d.y)); // el suelo infinito queda tras la niebla
  o_color = vec4(encode(c), 1.);
}
