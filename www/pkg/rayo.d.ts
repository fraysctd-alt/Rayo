/* tslint:disable */
/* eslint-disable */

export class Engine {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Cubo de lado 1. La textura se repite en cada cara; con `faces`, la imagen es una tira de 6 cuadros:
     * derecha, izquierda, arriba, abajo, frente (+Z) y atrás.
     */
    addCube(faces?: boolean | null): number;
    /**
     * Registra una malla y genera sus niveles de detalle. Triángulos en sentido antihorario.
     * `uvs` solo hace falta para ponerle textura; la (0, 0) es la esquina superior izquierda de la imagen.
     */
    addMesh(positions: Float32Array | number[], normals: Float32Array | number[], indices: Uint32Array | number[], uvs?: Float32Array | number[] | null): number;
    /**
     * Cuadrado vertical de lado 1, visible por los dos lados: dibujos, carteles, partículas.
     */
    addPlane(): number;
    /**
     * Esfera de radio 1.
     */
    addSphere(): number;
    /**
     * Avisa de un corte de plano: el siguiente frame no se desenfoca por el salto de la cámara o de los objetos.
     */
    cut(): void;
    constructor(canvas: HTMLCanvasElement);
    /**
     * Objeto bajo el punto (x, y), en coordenadas de -1 a 1 con la Y hacia arriba.
     */
    pick(x: number, y: number): Hit | undefined;
    /**
     * Quita un objeto. El último de la malla pasa a ocupar su índice.
     */
    remove(mesh: number, index: number): void;
    /**
     * Dibuja un frame. Ajusta la resolución del canvas a su tamaño en pantalla.
     */
    render(): void;
    /**
     * Luz ambiente propia, para interiores. Sin argumentos vuelve a ser la del cielo.
     */
    setAmbient(color?: number | null, intensity?: number | null): void;
    /**
     * `fov` vertical en grados.
     */
    setCamera(ex: number, ey: number, ez: number, tx: number, ty: number, tz: number, fov: number, near: number, far: number): void;
    /**
     * Coloca una de las 16 lámparas (`slot` de 0 a 15). `range` es hasta dónde llega su luz; con intensidad 0 se apaga.
     * Las 4 primeras encendidas proyectan sombras. Los objetos que emiten luz no las tapan: la bombilla va en el mismo punto.
     */
    setLamp(slot: number, x: number, y: number, z: number, color: number, intensity: number, range: number): void;
    /**
     * Cambia el material de un objeto que ya existe.
     */
    setMaterial(mesh: number, index: number, color: number, metallic: number, roughness: number, emissive: number, opacity?: number | null): void;
    /**
     * Dirección hacia el sol. Cerca del horizonte, la luz y el cielo pasan a atardecer; muy por debajo, a noche.
     * `color` y `intensity` tiñen y escalan su luz directa (blanco y 1 si se omiten).
     */
    setSun(x: number, y: number, z: number, color?: number | null, intensity?: number | null): void;
    /**
     * Pone una textura a todos los objetos de la malla; se multiplica por el color de cada uno.
     * `pixelated` conserva los píxeles nítidos de cerca. Lo transparente de la imagen se recorta;
     * con `translucent` se mezcla con lo de detrás (humo, cristal), a cambio de no proyectar sombra.
     */
    setTexture(mesh: number, image: TexImageSource, pixelated?: boolean | null, translucent?: boolean | null): void;
    /**
     * Crea un objeto con su propio material PBR y devuelve su índice dentro de la malla. `color` es 0xRRGGBB
     * y `opacity` va de 0 a 1 (1 si se omite).
     */
    spawn(mesh: number, color: number, metallic: number, roughness: number, emissive: number, opacity?: number | null): number;
    /**
     * Vista directa, sin copia, de las transformaciones: 12 floats por objeto,
     * `x y z · qx qy qz qw sx sy sz ·`. Los huecos 3 y 11 son el material: no los toques.
     * Pídela en cada frame en que muevas algo y no la guardes: marca la malla como modificada
     * y deja de ser válida si la memoria de WASM crece.
     */
    transforms(mesh: number): Float32Array;
    /**
     * Objetos que la cámara dibujó en el último frame.
     */
    readonly drawn: number;
    /**
     * Triángulos del último frame, sombras incluidas.
     */
    readonly triangles: number;
    /**
     * Radio de la oclusión ambiental en unidades de la escena.
     */
    aoRadius: number;
    /**
     * Diámetro de la lente en unidades de la escena; 0 lo enfoca todo.
     */
    aperture: number;
    exposure: number;
    /**
     * Distancia a la que la imagen está enfocada.
     */
    focus: number;
    /**
     * Densidad de niebla por unidad de distancia; 0 la apaga.
     */
    fog: number;
    /**
     * Fracción del frame con el obturador abierto; 0 lo apaga, 0.5 es lo habitual en cine.
     */
    motionBlur: number;
    /**
     * Hasta qué distancia de la cámara hay sombras; 0 las apaga.
     */
    shadowDistance: number;
}

export class Hit {
    private constructor();
    free(): void;
    [Symbol.dispose](): void;
    distance: number;
    index: number;
    mesh: number;
}

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_engine_free: (a: number, b: number) => void;
    readonly __wbg_get_engine_aoRadius: (a: number) => number;
    readonly __wbg_get_engine_aperture: (a: number) => number;
    readonly __wbg_get_engine_exposure: (a: number) => number;
    readonly __wbg_get_engine_focus: (a: number) => number;
    readonly __wbg_get_engine_fog: (a: number) => number;
    readonly __wbg_get_engine_motionBlur: (a: number) => number;
    readonly __wbg_get_engine_shadowDistance: (a: number) => number;
    readonly __wbg_get_hit_distance: (a: number) => number;
    readonly __wbg_get_hit_index: (a: number) => number;
    readonly __wbg_get_hit_mesh: (a: number) => number;
    readonly __wbg_hit_free: (a: number, b: number) => void;
    readonly __wbg_set_engine_aoRadius: (a: number, b: number) => void;
    readonly __wbg_set_engine_aperture: (a: number, b: number) => void;
    readonly __wbg_set_engine_exposure: (a: number, b: number) => void;
    readonly __wbg_set_engine_focus: (a: number, b: number) => void;
    readonly __wbg_set_engine_fog: (a: number, b: number) => void;
    readonly __wbg_set_engine_motionBlur: (a: number, b: number) => void;
    readonly __wbg_set_engine_shadowDistance: (a: number, b: number) => void;
    readonly __wbg_set_hit_distance: (a: number, b: number) => void;
    readonly __wbg_set_hit_index: (a: number, b: number) => void;
    readonly __wbg_set_hit_mesh: (a: number, b: number) => void;
    readonly engine_addCube: (a: number, b: number, c: number) => void;
    readonly engine_addMesh: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => void;
    readonly engine_addPlane: (a: number, b: number) => void;
    readonly engine_addSphere: (a: number, b: number) => void;
    readonly engine_cut: (a: number) => void;
    readonly engine_drawn: (a: number) => number;
    readonly engine_new: (a: number, b: any) => void;
    readonly engine_pick: (a: number, b: number, c: number) => number;
    readonly engine_remove: (a: number, b: number, c: number, d: number) => void;
    readonly engine_render: (a: number, b: number) => void;
    readonly engine_setAmbient: (a: number, b: number, c: number) => void;
    readonly engine_setCamera: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number) => void;
    readonly engine_setLamp: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly engine_setMaterial: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number) => void;
    readonly engine_setSun: (a: number, b: number, c: number, d: number, e: number, f: number) => void;
    readonly engine_setTexture: (a: number, b: number, c: number, d: any, e: number, f: number) => void;
    readonly engine_spawn: (a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number) => void;
    readonly engine_transforms: (a: number, b: number, c: number) => void;
    readonly engine_triangles: (a: number) => number;
    readonly __wbindgen_export: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_export2: (a: number) => void;
    readonly __wbindgen_export3: (a: number, b: number) => number;
    readonly __wbindgen_export4: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_export5: (a: number, b: number, c: number) => void;
    readonly __wbindgen_add_to_stack_pointer: (a: number) => number;
    readonly __wbindgen_export6: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
