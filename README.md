# Rayo

Motor 3D para la web escrito en Rust y WebAssembly. Dibuja decenas de miles de objetos en movimiento con muy poco trabajo de CPU.

![Mar de cubos de colores que ondula bajo esferas metálicas con sombras y reflejos](captura.jpg)

## Para qué sirve

Para escenas web con muchos objetos que se mueven a la vez y a los que quieres poder apuntar o hacer clic:

- Visualización de datos en 3D: nubes de puntos, barras, mapas de alturas.
- Simulaciones: partículas, multitudes, enjambres, tráfico.
- Juegos y experiencias interactivas con miles de elementos.
- Gemelos digitales y configuradores con muchas piezas.

Trae de serie materiales físicos (PBR), sombras en cascada, oclusión ambiental, cielo con nubes que se refleja, brillo HDR, antialiasing y niveles de detalle automáticos.

## Comparado con three.js

100.000 objetos que se mueven y giran en cada frame, con sombras. Tiempos medianos con three.js 0.188 en un servidor de 4 núcleos **sin GPU**, así que el frame completo va por software:

| | Rayo | `InstancedMesh` | `BatchedMesh` | un `Mesh` por objeto |
|---|---|---|---|---|
| CPU por frame | 4,5 ms | 12,3 ms | 53,2 ms | 275 ms |
| Saber qué hay bajo el puntero | 0,5 ms | 10,1 ms | 24,3 ms | 14,0 ms |
| Frame completo | 1,4 s | 14,2 s | 15,2 s | 6,7 s |

La demo incluye un botón para repetir la medición en tu equipo. Con pocos objetos la diferencia no se nota.

**Todavía no tiene** texturas, transparencias, carga de glTF, animación de esqueletos, jerarquías ni WebGPU, y no se recupera si el navegador pierde el contexto gráfico. Si necesitas algo de eso, usa three.js.

## Apoya el proyecto

**Meta: 20.000 USD**, para mejorar mi estudio y producir mejoras significativas en Rayo.

Si te resulta útil, puedes ayudar a alcanzarla en [GitHub Sponsors](https://github.com/sponsors/fraysctd-alt). Dar una estrella al repositorio o compartirlo también ayuda.

## Uso

No hay que instalar ni compilar nada. Copia esto en un archivo `.html` y ábrelo:

```html
<!doctype html>
<canvas style="display:block;width:100%;height:95vh"></canvas>
<script type="module">
import init, { Engine } from 'https://cdn.jsdelivr.net/gh/fraysctd-alt/Rayo@31f7a108c3c13e59ae0fce71234278eadbc39ef9/www/pkg/rayo.js';

await init();
const engine = new Engine(document.querySelector('canvas'));

const spheres = engine.addSphere();                       // también addCube() y addMesh(posiciones, normales, índices)
const i = engine.spawn(spheres, 0xf2b632, 1, 0.2, 0);     // color, metal, rugosidad, emisión (0 a 1)

engine.setCamera(0, 3, 8,  0, 0, 0,  50, 0.1, 500);       // posición, objetivo, fov vertical, near, far
engine.setSun(0.5, 0.4, 0.3);

function frame(t) {
  const m = engine.transforms(spheres);                   // 12 floats por objeto, sin copia
  m[i * 12 + 1] = Math.sin(t / 500);                      // x y z · qx qy qz qw sx sy sz ·
  engine.render();
  requestAnimationFrame(frame);
}
requestAnimationFrame(frame);

const hit = engine.pick(0, 0);                            // { mesh, index, distance } o undefined
</script>
```

Para servirlo desde tu web, copia `rayo.js` y `rayo_bg.wasm` de [`www/pkg`](www/pkg), siempre juntos. Son 48 KB de WebAssembly comprimido. `rayo.d.ts` trae los tipos de TypeScript.

- Pide `transforms()` en cada frame en que muevas algo y no guardes el resultado: así el motor sabe qué ha cambiado, y la vista caduca si la memoria de WASM crece.
- Los huecos 3 y 11 de cada objeto guardan su material. No los toques.
- Escala 0 oculta un objeto. `remove(malla, índice)` lo borra, y el último pasa a ocupar su índice.
- Ajustes: `fog`, `exposure`, `shadowDistance` (0 apaga las sombras) y `aoRadius`.

## Ver la demo

Con Node y Python 3, sin necesidad de Rust. Node solo se usa para traer three.js, con el que se compara:

```sh
npm install
npm start        # http://localhost:8080
```

## Compilar

Solo si cambias el motor. Hace falta Rust con el target `wasm32-unknown-unknown` y `cargo install wasm-pack`:

```sh
npm run build    # regenera www/pkg
cargo test
```

`src/scene.rs` es el núcleo sin GPU (culling, LOD, cascadas, picking), `src/lib.rs` la API y la secuencia de render, y `www/bench.js` la comparativa con three.js.

## Licencia

[MIT](LICENSE)
