#version 300 es
precision highp float;
precision highp int;

// El color HDR se guarda en RGB10_A2 comprimido y en raíz: MSAA promedia bien los bordes brillantes y pesa la mitad que RGBA16F.
vec3 encode(vec3 c) { return sqrt(c / (1. + max(c.r, max(c.g, c.b)))); }
vec3 decode(vec3 e) { vec3 c = e * e; return c / max(1. - max(c.r, max(c.g, c.b)), 1e-3); }

vec3 sun_color(vec3 sun) {
  return mix(vec3(1., .42, .14), vec3(1., .95, .86), smoothstep(0., .45, sun.y)) * 9. * smoothstep(-.08, .12, sun.y);
}

// Cielo analítico sin nubes. `rough` = 0 es la vista directa, 1 es la media de toda la semiesfera (luz ambiente).
vec3 sky(vec3 d, float rough, vec3 sun) {
  float day = smoothstep(-.15, .35, sun.y);
  vec3 zenith = mix(vec3(.05, .07, .16), vec3(.13, .32, .82), day);
  vec3 horizon = mix(vec3(.75, .36, .22), vec3(.66, .82, 1.), day);
  vec3 ground = mix(vec3(.09, .075, .08), vec3(.27, .25, .23), day);
  float w = mix(.01, 1., rough);
  vec3 up = mix(horizon, zenith, pow(clamp(d.y, 0., 1.), mix(.45, .8, rough)) * mix(1., .5, rough));
  float s = max(dot(d, sun), 0.);
  up += sun_color(sun) * (.035 * pow(s, 6.) + .12 * pow(s, mix(180., 6., sqrt(rough))));
  float night = mix(.015, 1., smoothstep(-.4, -.02, sun.y)); // con el sol muy por debajo del horizonte es de noche
  return night * mix(ground, up, smoothstep(-w * (2. - rough), w * rough, d.y));
}

// Color de la niebla mirando hacia `d`: el del cielo justo sobre el horizonte.
vec3 haze(vec3 d, vec3 sun) { return sky(normalize(vec3(d.x, max(d.y, .02), d.z)), .3, sun); }

// Profundidad lineal a partir del z-buffer. `proj` = 1/P00, 1/P11, near, far.
float linear_depth(float z, vec4 proj) { return proj.z * proj.w / (proj.w - z * (proj.w - proj.z)); }
