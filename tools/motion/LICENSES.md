# Procedencia de los recursos

| Recurso | Origen | Licencia o uso |
|---|---|---|
| `models/character_female.glb`, `models/character_male.glb`, `models/myos.blend` | Adaptación de los recursos CC0 de MakeHuman con `prepare.py` y `build.py`. Cabeza, punteras, ajuste a pose A y división muscular realizados para Myos. Sin datos de movimiento externos. | MIT o Apache-2.0, como el repositorio |
| `surface.npz` | Superficies adaptadas de [MPFB 2](https://github.com/makehumancommunity/mpfb2/tree/30c159e4632ce72a6c0c6ec9650987cf432608cc/src/mpfb/data) a partir de la base hm08, los objetivos de forma, las referencias articulares y los pesos de game_engine. | [CC0, licencia de los recursos de MakeHuman](https://static.makehumancommunity.org/about/license.html) |
| `review/v1/*.glb` | Primera propuesta procedural creada en Blender para Myos. Solo se usa para la comparación local. | MIT o Apache-2.0 |
| `animations/`, `props/` y láminas de revisión | Movimiento y accesorios generados para Myos por `motion.py` y `equipment.py`. Las vistas se generan con `review.js` usando los GLB del proyecto. Las fichas enlazan las referencias de técnica. No se importaron capturas, vídeos o pistas de terceros. | MIT o Apache-2.0 |
| Generador, visor, iconos de controles y siluetas del catálogo | Código original de esta herramienta | MIT o Apache-2.0 |
| Wordmark y favicon | Archivos existentes de Myos en `../../brand/svg/` | Identidad del proyecto. Se aplica la guía de `../../brand/guidelines.md`. |
| Datos de ejercicios | El visor lee el archivo local del kit de Myos. El catálogo del proyecto se basa en free-exercise-db (Unlicense) y traducciones de Myos, según `../../assets/catalog/README.md`. | No se duplican datos ni imágenes del catálogo en los modelos. |
| Three.js y addons | Paquete npm `three` 0.188.0 | MIT. Texto incluido debajo. |
| Validador y pruebas de interfaz | `gltf-validator` y `playwright-core`, instalados solo como dependencias de desarrollo | Apache-2.0. No forman parte de los modelos. |

Los textos de la licencia del proyecto están en [LICENSE-MIT](../../LICENSE-MIT) y [LICENSE-APACHE](../../LICENSE-APACHE).

## Insumos de MakeHuman

Se usaron los datos de la revisión `30c159e4632ce72a6c0c6ec9650987cf432608cc` de MPFB 2. El generador de Myos utiliza únicamente recursos gráficos del directorio `src/mpfb/data`. El código del complemento queda fuera de esta herramienta.

- `3dobjs/base.obj` (hm08, © 2020 Data Collection AB, Joel Palmius y Jonas Hauquier).
- `mesh_metadata/basemesh_vertex_groups.json` y `rigs/standard/weights.game_engine.json`.
- `targets/macrodetails/{african,asian,caucasian}-{female,male}-young.target.gz` y `targets/macrodetails/universal-{female,male}-young-maxmuscle-averageweight.target.gz`. Se combinan los tres perfiles por partes iguales y se ajusta la musculatura.

## Three.js

The MIT License

Copyright © 2010-2026 three.js authors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
