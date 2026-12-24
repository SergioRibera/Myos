# Myos · Laboratorio 3D

Herramienta local de revisión independiente de la aplicación Rust y del sitio público. Etapa 2 del pedido del kit. La pestaña **Animados** reúne los tres pilotos para revisión con ambos cuerpos. Los demás ejercicios muestran el mapa muscular en pose A.

## Abrir el visor

Desde la raíz de Myos, con Node.js 24 y npm, ejecutá lo siguiente. Si ya instalaste las dependencias, alcanza con `npm start` desde esta carpeta.

```sh
cd tools/motion
npm ci
npm start
```

Abrí [el visor local](http://127.0.0.1:4173). El servidor escucha solo en la interfaz local. Lee `~/.cache/myos-kit/animaciones/ejercicios.json` en cada carga. Para cambiar el archivo o el puerto, usá `MYOS_CATALOG` y `PORT`. El navegador necesita WebGL 2.

Si el visor ya está activo como servicio temporal de usuario, no hace falta ejecutar otro servidor. Podés detener ese servicio con `systemctl --user stop myos-motion-review.service`. No se habilitó el arranque automático.

- Usá el botón de reproducción o la barra espaciadora para pausar. Las flechas permiten avanzar o retroceder un cuadro. También podés arrastrar la línea de tiempo y elegir de 0,25× a 1,5×.
- Seleccioná un ejercicio para ver sus músculos y pasos. Los tres pilotos están primero, seguidos de los demás ejercicios de inicio. Nueve fichas del kit solo tienen instrucciones en inglés.
- Girá con el botón izquierdo, desplazá la vista con el derecho y acercá con la rueda. Los botones de cámara restablecen el encuadre. Usá la cámara fotográfica para guardar un PNG y Escape para salir de la vista ampliada.
- Tocá una región para aislarla por lado. Tocá otra vez, o elegí **Según el ejercicio**, para volver al mapa de la ficha. El naranja identifica los músculos principales y el turquesa los secundarios. El mapa es una aproximación visual por regiones superficiales. No representa actividad medida.
- **Versión anterior** intercambia los cuerpos conservando la cámara. **Ropa deportiva** enciende la capa gráfica del visor. Ninguna de las dos opciones cambia los archivos de producción.
- **Proceso** incluye la jerarquía de huesos, el informe y las descargas. Para ver los huesos en Blender, habilitá las superposiciones de la vista 3D.

## Archivos de producción

Los GLB de `models/` son los archivos individuales en metros, con Y arriba, frente +Z y los pies sobre el origen del suelo. Cada uno contiene una copia del mismo esqueleto. El archivo editable `models/myos.blend` muestra ambas copias desplazadas lateralmente para comparar. Las transformaciones de presentación se aplican después de exportar.

La segunda versión parte de `surface.npz`, que contiene las dos superficies preparadas, la topología, los pesos y el esqueleto. Se puede generar el proyecto sin red. Para repetir la preparación opcional, reuní los once archivos de [la lista de insumos](LICENSES.md#insumos-de-makehuman) en una carpeta plana, conservando sus nombres. Ejecutá `blender -b --factory-startup --python-exit-code 1 -P prepare.py -- /ruta/a/insumos` antes de `npm run build`.

Las coordenadas de `build.py` se definen en milímetros, con las coordenadas izquierda anatómica, altura y frente. La rutina `v` las convierte al espacio de Blender. Los materiales se asignan por cara. Las coordenadas UV quedan disponibles en el archivo de Blender y se omiten del GLB porque los colores se controlan por material. Para conservar cambios manuales en la escena, guardá una copia antes de regenerarla.

## Pilotos

| Ejercicio | Tiempo | Revisión |
|---|---:|---|
| [Sentadilla](http://127.0.0.1:4173/#bodyweight-squat) | 4,2 s | [Frente y perfil](review/bodyweight-squat.png) |
| [Remo en polea](http://127.0.0.1:4173/#seated-cable-rows) | 5 s | [Frente y perfil](review/seated-cable-rows.png) |
| [Press con mancuernas](http://127.0.0.1:4173/#dumbbell-bench-press) | 4,8 s | [Frente y perfil](review/dumbbell-bench-press.png) |

Cada par `animations/<slug>.glb` y `animations/<slug>.json` representa una repetición. El GLB tiene el esqueleto en reposo, la traslación de cadera, las rotaciones locales y, cuando corresponda, nodos de equipo en el espacio de la escena. Para las pistas constantes solo se guardan los dos extremos. El visor asocia las pistas por nombre con los huesos y las instancias de `props/`. Los tiempos incluyen la clave final idéntica a la inicial. El reproductor y la vista Blender evitan repetir ese cuadro en cada vuelta.

`motion.py` resuelve cadenas de dos segmentos por cuadro con pies o muñecas como objetivos. La aceleración y el frenado siguen una curva de coseno. Se ajustaron el apoyo posterior y los pesos de la espalda en ambos cuerpos para compartir banco y asiento. La polea muestra un tramo recto que entra en la guía. La pila es una referencia fija sin simulación de cargas. Los cinco dedos de cada mano se articulan con un solo hueso por dedo.

### Auditoría de movimiento

El [informe de revisión](review/audit.json) se calcula con `audit.py` a partir de los GLB exportados. Recorre los cuadros a 30 Hz y reconstruye cada superficie con los pesos y las matrices de enlace. Se comprueba lo siguiente.

- Coincidencia de extremos, tiempos y rutas de las pistas.
- Desplazamiento de los vértices de apoyo a menos de 2 mm del plano en el primer cuadro. Para las manos se sigue el centro de agarre relativo a la pieza. Las holguras del asiento y del banco se miden respecto a sus planos superiores.
- Intersecciones triangulares del cuerpo con cada accesorio y entre regiones separadas del cuerpo, incluidas las dos piernas, los antebrazos y las manos entre sí y contra torso y piernas. Se excluyen pliegues entre huesos vecinos y uniones mecánicas entre accesorios.
- Ángulos de rodilla, codo, cadera, hombro y tobillo en grados. Los intervalos de `screening_deg` son umbrales internos de detección de anomalías. La validación profesional de la técnica queda pendiente. La prueba discreta no garantiza el comportamiento entre cuadros.

## Verificación

```sh
npm test
npm run build
npm run preview
CHROME=/ruta/al/binario/chromium npm run review
CHROME=/ruta/al/binario/chromium npm run test:viewer
```

- `npm test` valida los cuerpos, accesorios y clips con glTF Validator, compara los huesos y las matrices inversas de reposo, comprueba los materiales, el límite de triángulos, los pesos y la altura del suelo. Escribe `models/validation.json`.
- `npm run build` regenera la escena y ambos GLB con Blender 5.3 en segundo plano y ejecuta `npm run pilots` para regenerar las pistas, accesorios e informe, y validar el conjunto.
- `npm run preview` crea una escena Blender editable por ejercicio en `review/`. Estos archivos de trabajo locales se excluyen del control de versiones.
- `npm run review` obtiene de la web las láminas PNG con tres posiciones y dos vistas por ejercicio. Requiere el servidor local activo.
- `npm run test:viewer` requiere el servidor en ejecución y un Chromium instalado. El ensayo usa los conteos del kit actual. Para guardar capturas, indicá un directorio existente en `SHOTS`.
- Durante la revisión en Blender se comprobó una isla cerrada por cuerpo, sin caras degeneradas ni intersecciones detectadas en reposo. La flexión extrema sigue siendo una prueba visual del rig. La unión del hombro puede perder volumen si se eleva solo el brazo sin acompañar con la clavícula.

## Próximas etapas del pedido

Después de aprobar los tres pilotos se podrá avanzar a los otros 24 ejercicios iniciales. El último grupo contiene 730 ejercicios. El pedido requiere aprobación entre etapas y revisión de un entrenador antes de publicar.

Ver [procedencia y licencias](LICENSES.md).
