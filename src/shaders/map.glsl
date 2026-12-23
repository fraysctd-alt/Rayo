uniform sampler2D u_map;
in vec2 v_uv;
// La textura se guarda premultiplicada: al filtrar, los píxeles transparentes no manchan el borde de los dibujos.
vec4 map_color() {
  vec4 t = texture(u_map, v_uv);
  return vec4(pow(t.rgb / max(t.a, 1. / 255.), vec3(2.2)), t.a);
}
