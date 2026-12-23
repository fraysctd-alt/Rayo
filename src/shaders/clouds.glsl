float hash(vec2 p) { p = fract(p * vec2(123.34, 456.21)); p += dot(p, p + 45.32); return fract(p.x * p.y); }
float noise(vec2 p) {
  vec2 i = floor(p), f = fract(p);
  f = f * f * (3. - 2. * f);
  return mix(mix(hash(i), hash(i + vec2(1, 0)), f.x), mix(hash(i + vec2(0, 1)), hash(i + vec2(1, 1)), f.x), f.y);
}
vec3 cloudy_sky(vec3 d, vec3 sun) {
  vec3 c = sky(d, 0., sun);
  if (d.y < .01) return c;
  vec2 p = d.xz / (d.y + .12) * 1.3 + 7.;
  float f = 0., a = .5;
  for (int i = 0; i < 6; i++) { f += a * noise(p); p = mat2(1.6, 1.2, -1.2, 1.6) * p; a *= .5; }
  float density = smoothstep(.46, .78, f) * smoothstep(.01, .22, d.y);
  float s = max(dot(d, sun), 0.);
  vec3 lit = sun_color(sun) * (.16 + .5 * pow(s, 10.)) * (1.15 - density * .55) + sky(vec3(0, 1, 0), 1., sun) * .55;
  return mix(c, lit, density * .85);
}
