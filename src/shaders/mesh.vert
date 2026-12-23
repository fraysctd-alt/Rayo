layout(location = 0) in vec3 a_pos;
layout(location = 1) in vec3 a_normal;
layout(location = 2) in uint a_id;
uniform highp usampler2D u_instances;
uniform mat4 u_vp;
out vec3 v_pos;
out vec3 v_normal;
flat out vec3 v_color;
flat out vec3 v_material; // metal, rugosidad, emisión

vec3 rotate(vec4 q, vec3 v) { return v + 2. * cross(q.xyz, cross(q.xyz, v) + q.w * v); }
vec3 unpack(uint u) { return vec3((u >> 16) & 255u, (u >> 8) & 255u, u & 255u) / 255.; }

void main() {
  ivec2 c = ivec2(int(a_id & 511u) * 3, int(a_id >> 9));
  uvec4 t0 = texelFetch(u_instances, c, 0);
  uvec4 t1 = texelFetch(u_instances, c + ivec2(1, 0), 0);
  uvec4 t2 = texelFetch(u_instances, c + ivec2(2, 0), 0);
  vec4 q = uintBitsToFloat(t1);
  vec3 scale = uintBitsToFloat(t2.xyz);
  v_pos = uintBitsToFloat(t0.xyz) + rotate(q, a_pos * scale);
  v_normal = rotate(q, a_normal / scale);
  v_color = pow(unpack(t0.w), vec3(2.2));
  v_material = unpack(t2.w);
  gl_Position = u_vp * vec4(v_pos, 1.);
}
