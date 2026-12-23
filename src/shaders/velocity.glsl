uniform vec3 u_scale; // de NDC a píxeles recorridos con el obturador abierto, y máximo
out vec4 o;
void write_velocity(vec4 now, vec4 was) {
  vec2 v = was.w > 0. ? (now.xy / now.w - was.xy / was.w) * u_scale.xy : vec2(0.);
  v *= min(1., u_scale.z / max(length(v), 1e-4));
  o = vec4(v / u_scale.z * .5 + .5, 0., 1.);
}
