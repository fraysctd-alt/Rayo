// La misma escena en Rayo y en three.js, medida igual: N objetos que se mueven y giran en cada frame, con sombras.
import { Engine } from './pkg/rayo.js';

const PALETTE = [0xe8503a, 0xf2b632, 0x2f6fde, 0xf4f1ea, 0x1d1f27, 0x37b6a4, 0xd9a441, 0x8d5bd6];
const material = i => ({ color: PALETTE[i % 8], metal: i % 3 === 0 ? 1 : 0, rough: 0.15 + (i % 5) * 0.17 });
const FOV = 50, NEAR = 0.1, FAR = 600, SUN = [0.5, 0.7, 0.35];

// Posición, giro y escala de todos los objetos en el instante t: 8 floats por objeto. Mitad cubos, mitad esferas.
// Se calcula fuera del cronómetro: es trabajo de la aplicación, no del motor.
function pose(p, n, t) {
  const side = Math.ceil(Math.sqrt(n));
  for (let i = 0, k = 0; i < n; i++, k += 8) {
    const x = (i % side) - side / 2, z = ((i / side) | 0) - side / 2, a = t + i * 0.37;
    p[k] = x * 2.2; p[k + 1] = Math.sin(x * 0.21 + t) * Math.cos(z * 0.17 + t) * 3; p[k + 2] = z * 2.2;
    p[k + 4] = Math.sin(a / 2); p[k + 6] = Math.cos(a / 2);
    p[k + 7] = 0.55 + (i % 7) * 0.06;
  }
}
const camera = (side, t) => [Math.sin(t * 0.3) * 20, 14, side * 0.55, 0, 0, 0];

function rayo(canvas, n) {
  const side = Math.ceil(Math.sqrt(n)), e = new Engine(canvas);
  const ids = [e.addCube(), e.addSphere()];
  for (let i = 0; i < n; i++) { const m = material(i >> 1); e.spawn(ids[i & 1], m.color, m.metal, m.rough, 0); }
  e.setSun(...SUN);
  return {
    gl: canvas.getContext('webgl2'),
    frame(t, p) {
      const views = [e.transforms(ids[0]), e.transforms(ids[1])];
      for (let i = 0, k = 0; i < n; i++, k += 8) {
        const v = views[i & 1], o = (i >> 1) * 12;
        v[o] = p[k]; v[o + 1] = p[k + 1]; v[o + 2] = p[k + 2];
        v[o + 4] = p[k + 3]; v[o + 5] = p[k + 4]; v[o + 6] = p[k + 5]; v[o + 7] = p[k + 6];
        v[o + 8] = v[o + 9] = v[o + 10] = p[k + 7];
      }
      e.setCamera(...camera(side, t), FOV, NEAR, FAR);
      e.render();
    },
    pick(x, y) { const h = e.pick(x, y); return h && h.index * 2 + h.mesh; },
    free() { e.free(); },
  };
}

// mode: 'mesh' (un Mesh por objeto), 'batched' (BatchedMesh) o 'instanced' (InstancedMesh)
async function three(canvas, n, mode) {
  const T = await import('./vendor/three.module.js');
  const side = Math.ceil(Math.sqrt(n));
  const renderer = new T.WebGLRenderer({ canvas, antialias: true });
  renderer.setPixelRatio(Math.min(devicePixelRatio, 2));
  renderer.setSize(canvas.clientWidth, canvas.clientHeight, false);
  renderer.toneMapping = T.ACESFilmicToneMapping;
  renderer.shadowMap.enabled = true;
  const scene = new T.Scene(), cam = new T.PerspectiveCamera(FOV, canvas.clientWidth / canvas.clientHeight, NEAR, FAR);
  scene.background = new T.Color(0xa9d1ff);
  scene.add(new T.HemisphereLight(0xa9d1ff, 0x45403a, 2.5));
  const sun = new T.DirectionalLight(0xfff2db, 4);
  sun.position.set(...SUN).multiplyScalar(150);
  sun.castShadow = true;
  sun.shadow.mapSize.set(2048, 2048);
  Object.assign(sun.shadow.camera, { left: -150, right: 150, top: 150, bottom: -150, far: 400 });
  scene.add(sun);

  const shapes = [new T.BoxGeometry(1, 1, 1), new T.SphereGeometry(1, 48, 24)];
  const standard = m => new T.MeshStandardMaterial({ color: m.color, metalness: m.metal, roughness: m.rough });
  const m4 = new T.Matrix4(), pos = new T.Vector3(), quat = new T.Quaternion(), scale = new T.Vector3();
  const matrix = (p, k) => m4.compose(pos.set(p[k], p[k + 1], p[k + 2]), quat.set(p[k + 3], p[k + 4], p[k + 5], p[k + 6]), scale.setScalar(p[k + 7]));
  const objects = [], color = new T.Color();
  let move, id;
  if (mode === 'mesh') {
    const mats = Array.from({ length: 120 }, (_, i) => standard(material(i)));
    for (let i = 0; i < n; i++) objects.push(new T.Mesh(shapes[i & 1], mats[(i >> 1) % 120]));
    move = (i, p, k) => {
      const o = objects[i];
      o.position.set(p[k], p[k + 1], p[k + 2]); o.quaternion.set(p[k + 3], p[k + 4], p[k + 5], p[k + 6]); o.scale.setScalar(p[k + 7]);
    };
    id = h => objects.indexOf(h.object);
  } else if (mode === 'instanced') {
    for (const g of shapes) objects.push(new T.InstancedMesh(g, standard({ color: 0xffffff, metal: 0.3, rough: 0.5 }), n >> 1));
    for (let i = 0; i < n; i++) objects[i & 1].setColorAt(i >> 1, color.set(material(i >> 1).color));
    for (const o of objects) { o.instanceMatrix.setUsage(T.DynamicDrawUsage); o.frustumCulled = false; }
    move = (i, p, k) => objects[i & 1].setMatrixAt(i >> 1, matrix(p, k));
    id = h => h.instanceId * 2 + objects.indexOf(h.object);
  } else {
    const count = s => [s.attributes.position.count, s.index.count], [a, b] = shapes.map(count);
    const batch = new T.BatchedMesh(n, a[0] + b[0], a[1] + b[1], standard({ color: 0xffffff, metal: 0.3, rough: 0.5 }));
    const g = shapes.map(s => batch.addGeometry(s));
    for (let i = 0; i < n; i++) batch.setColorAt(batch.addInstance(g[i & 1]), color.set(material(i >> 1).color));
    batch.frustumCulled = false;
    objects.push(batch);
    move = (i, p, k) => batch.setMatrixAt(i, matrix(p, k));
    id = h => h.batchId;
  }
  for (const o of objects) { o.castShadow = o.receiveShadow = true; scene.add(o); }
  const ray = new T.Raycaster(), ndc = new T.Vector2();
  return {
    gl: renderer.getContext(),
    frame(t, p) {
      for (let i = 0; i < n; i++) move(i, p, i * 8);
      if (mode === 'instanced') for (const o of objects) { o.instanceMatrix.needsUpdate = true; o.boundingSphere = null; }
      const c = camera(side, t);
      cam.position.set(c[0], c[1], c[2]);
      cam.lookAt(c[3], c[4], c[5]);
      renderer.render(scene, cam);
    },
    pick(x, y) {
      ray.setFromCamera(ndc.set(x, y), cam);
      const h = ray.intersectObjects(objects, false)[0];
      return h && id(h);
    },
    free() { for (const o of objects) o.dispose?.(); renderer.dispose(); },
  };
}

const median = a => a.sort((x, y) => x - y)[a.length >> 1];
const time = f => { const t = performance.now(); f(); return performance.now() - t; };

/** variant: 'rayo' | 'mesh' | 'batched' | 'instanced'. Tiempos en ms, medianas. */
export async function measure(variant, n, box, budget = 4000) {
  const canvas = document.createElement('canvas');
  canvas.style.cssText = 'width:100%;height:100%;display:block';
  box.replaceChildren(canvas);
  if (variant !== 'rayo') await import('./vendor/three.module.js'); // la descarga no cuenta
  const poses = new Float32Array(n * 8);
  pose(poses, n, 0);
  const t0 = performance.now();
  const s = variant === 'rayo' ? rayo(canvas, n) : await three(canvas, n, variant);
  const pixel = new Uint8Array(4), wait = () => s.gl.readPixels(0, 0, 1, 1, s.gl.RGBA, s.gl.UNSIGNED_BYTE, pixel);
  s.frame(0, poses); wait();
  const start = performance.now() - t0;
  const cpu = [], total = [], picks = [], hits = [];
  const end = performance.now() + budget;
  for (let k = 1; k <= 60 && (k <= 8 || performance.now() < end); k++) {
    pose(poses, n, k / 30);
    const t = performance.now();
    const c = time(() => s.frame(k / 30, poses));
    wait(); // espera a la GPU, para que un frame no pague la cola del anterior
    if (k > 3) { cpu.push(c); total.push(performance.now() - t); }
    if (k % 8 === 0) await new Promise(requestAnimationFrame);
  }
  pose(poses, n, 1);
  s.frame(1, poses); wait();
  for (let k = 0; k < 25; k++) {
    const x = Math.sin(k * 2.4) * 0.8, y = -0.1 - (k % 9) * 0.09;
    let hit;
    picks.push(time(() => { hit = s.pick(x, y); }));
    hits.push(hit ?? -1);
  }
  const result = { variant, n, cpu: median(cpu), total: median(total), pick: median(picks), start, hits };
  s.free();
  s.gl.getExtension('WEBGL_lose_context')?.loseContext();
  return result;
}
