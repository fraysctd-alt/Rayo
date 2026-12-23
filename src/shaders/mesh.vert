layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in uint a_id;
layout(location = 3) in vec2 a_uv;
uniform highp usampler2D u_instances;
uniform mat4 u_vp;

struct Instance { vec3 pos; uint color; vec4 rot; vec3 scale; uint material; };

Instance load(highp usampler2D t, uint id) {
  ivec2 c = ivec2(int(id & 511u) * 3, int(id >> 9));
  uvec4 t0 = texelFetch(t, c, 0), t1 = texelFetch(t, c + ivec2(1, 0), 0), t2 = texelFetch(t, c + ivec2(2, 0), 0);
  return Instance(uintBitsToFloat(t0.xyz), t0.w, uintBitsToFloat(t1), uintBitsToFloat(t2.xyz), t2.w);
}
vec3 rotate(vec4 q, vec3 v) { return v + 2. * cross(q.xyz, cross(q.xyz, v) + q.w * v); }
vec3 place(Instance i) { return i.pos + rotate(i.rot, a_pos * i.scale); }

#ifdef VELOCITY
uniform highp usampler2D u_previous;
uniform mat4 u_previous_vp;
uniform uint u_moved; // cuántas instancias tienen posición en el frame anterior
out vec4 v_now;
out vec4 v_was;

void main() {
  Instance now = load(u_instances, a_id), was = now;
  if (a_id < u_moved) was = load(u_previous, a_id);
  if (was.scale == vec3(0.)) was = now; // estaba oculto: aparece, no se mueve
  v_now = u_vp * vec4(place(now), 1.);
  v_was = u_previous_vp * vec4(place(was), 1.);
  gl_Position = v_now;
}
#else
out vec3 v_pos;
out vec3 v_normal;
out vec2 v_uv;
flat out vec4 v_color;
flat out vec3 v_material; // metal, rugosidad, emisión

vec4 unpack(uint u) { return vec4((u >> 16) & 255u, (u >> 8) & 255u, u & 255u, u >> 24) / 255.; }

void main() {
  Instance i = load(u_instances, a_id);
  v_pos = place(i);
  v_normal = rotate(i.rot, a_normal / i.scale);
  v_uv = a_uv;
  vec4 c = unpack(i.color);
  v_color = vec4(pow(c.rgb, vec3(2.2)), c.a);
  v_material = unpack(i.material).rgb;
  gl_Position = u_vp * vec4(v_pos, 1.);
}
#endif
