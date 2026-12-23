in vec2 v_uv;
uniform sampler2D u_color;
uniform sampler2D u_ao;
uniform sampler2D u_bloom;
uniform float u_exposure;
out vec4 o;

// B-spline bicúbico en 4 lecturas: evita que los mips pequeños se vean a cuadros.
vec3 bicubic(sampler2D t, vec2 uv, float lod) {
  vec2 size = vec2(textureSize(t, int(lod)));
  vec2 p = uv * size - .5, f = fract(p);
  p -= f;
  vec2 f2 = f * f, f3 = f2 * f;
  vec2 w0 = (1. - f) * (1. - f) * (1. - f) / 6., w1 = (4. - 6. * f2 + 3. * f3) / 6., w3 = f3 / 6., w2 = 1. - w0 - w1 - w3;
  vec2 g0 = w0 + w1, g1 = w2 + w3;
  vec2 a = (p - .5 + w1 / g0) / size, b = (p + 1.5 + w3 / g1) / size;
  return (textureLod(t, vec2(a.x, a.y), lod).rgb * g0.x + textureLod(t, vec2(b.x, a.y), lod).rgb * g1.x) * g0.y
       + (textureLod(t, vec2(a.x, b.y), lod).rgb * g0.x + textureLod(t, vec2(b.x, b.y), lod).rgb * g1.x) * g1.y;
}

// Curva fílmica ACES (ajuste de Stephen Hill).
vec3 aces(vec3 c) {
  c = mat3(.59719, .076, .0284, .35458, .90834, .13383, .04823, .01566, .83777) * c;
  c = (c * (c + .0245786) - .000090537) / (c * (.983729 * c + .432951) + .238081);
  return clamp(mat3(1.60475, -.10208, -.00327, -.53108, 1.10813, -.07276, -.07367, -.00605, 1.07602) * c, 0., 1.);
}

void main() {
  vec3 c = decode(texelFetch(u_color, ivec2(gl_FragCoord.xy), 0).rgb);

  ivec2 at = ivec2(gl_FragCoord.xy) / 2, top = textureSize(u_ao, 0) - 1;
  vec3 mid = texelFetch(u_ao, min(at, top), 0).rgb;
  float depth = mid.r + mid.g / 255., sum = 0., weights = 0.;
  for (int y = -2; y < 2; y++) for (int x = -2; x < 2; x++) {
    vec3 s = texelFetch(u_ao, clamp(at + ivec2(x, y), ivec2(0), top), 0).rgb;
    float w = 1. / (.002 + abs(s.r + s.g / 255. - depth));
    sum += s.b * w;
    weights += w;
  }
  // La oclusión solo afecta a la luz ambiente: se atenúa donde ya pega el sol o hay emisión.
  float lum = dot(c, vec3(.2126, .7152, .0722));
  c *= mix(sum / weights, 1., clamp(lum * .45, 0., .75));

#ifdef AO_ONLY // antes de los desenfoques, para que la oclusión se desenfoque con la imagen
  o = vec4(encode(c), 1.);
#else
  for (float i = 1.; i < 6.; i++) c += bicubic(u_bloom, v_uv, i) * .22;
  c = aces(c * u_exposure);
  c = mix(c * 12.92, 1.055 * pow(c, vec3(1. / 2.4)) - .055, step(.0031308, c));
  float noise = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(.06711056, .00583715))));
  o = vec4(c + (noise - .5) / 255., 1.); // el ruido de medio nivel elimina las bandas en los degradados
#endif
}
