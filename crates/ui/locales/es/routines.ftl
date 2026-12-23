## Rutinas (R1, DB2)

nav-routines = Rutinas
routines-title = Rutinas
routines-create = Crear
routines-new = Nueva
routines-tab-own = Mías
routines-tab-assigned = Asignadas
routines-tab-saved = Guardadas
routines-own = Tus rutinas
routines-assigned = De tus profesionales
routines-saved = Guardadas de un enlace
routines-own-empty = Aquí aparecen las rutinas que creas o duplicas.
routines-assigned-empty = Aquí aparecen las rutinas que te manda tu entrenador cuando las agregas.
routines-saved-empty = Aquí aparecen las rutinas que guardas desde el enlace de alguien.
routines-active = Activa · semana { $week }
routines-next-day = Hoy toca { $letter }
routines-start-day = Empezar { $day }
routines-empty-title = Todavía no tienes rutinas
routines-empty-body = Una rutina planifica tus días: ejercicios en orden con sus series, repeticiones y descanso, para que cada sesión empiece lista.
routines-starter = Ver una rutina para empezar
routines-add = Agregar
routines-add-scratch = Desde cero
routines-add-scratch-detail = Tus días y ejercicios
routines-add-link = Desde enlace o QR
routines-add-link-detail = Alguien te compartió una
routines-add-import = Importar archivo
routines-add-import-detail = Strong, Hevy o CSV
routines-add-starter = Para empezar
routines-add-starter-detail = Armada con tu objetivo
routines-add-note = Importa CSV de Strong, Hevy o una planilla: revisamos cada ejercicio antes de guardar. El código QR de alguien abre Myos desde la cámara del teléfono. Una rutina nunca lleva tu historial ni tu cuerpo.
routines-deliveries = Te esperan
routines-deliveries-offline = Sin conexión: las rutinas que te mandaron tus profesionales aparecen cuando vuelvas a conectarte.
routines-delivery-from = Te la mandó tu profesional
routines-delivery-accept = Agregar
routines-delivery-dismiss = Descartar
routines-pick-title = Elige una rutina
routines-pick-body = Elige una a la izquierda para editarla, o crea una nueva.
routine-origin-own = Creada por ti
routine-origin-pro = De tu profesional
routine-origin-follows = Sigues sus cambios
routine-origin-saved = Guardada de un enlace
routine-subtitle = { $origin } · { $days ->
    [one] { $days } día
   *[other] { $days } días
}
routine-unreadable = No se puede abrir esta rutina
routine-action-edit = Editar
routine-action-duplicate = Duplicar
routine-action-rename = Cambiar nombre
routine-action-share = Compartir
routine-action-delete = Eliminar
routine-copy-name = { $name } (copia)
routine-duplicated = Rutina duplicada
routine-delete-title = ¿Eliminar esta rutina?
routine-delete-body = «{ $name }» sale de tus rutinas. Las sesiones que registraste con ella quedan en tu historial.
routine-sets = { $count ->
    [one] { $count } serie
   *[other] { $count } series
}
routine-rir = RIR { $value }
routine-rpe = RPE { $value }
routine-rest-min = { $minutes } min
routine-rest-sec = { $seconds } s
routine-day-letter = Día { $letter }
routine-day-chip = { $letter } · { $name }

## Editor de rutina (R2)

routine-edit-title = Editar rutina
routine-new-title = Nueva rutina
routine-name = Nombre
routine-name-hint = Empuje / Tirón / Piernas
routine-name-error = Ponle un nombre a la rutina.
routine-name-long = El nombre es demasiado largo.
routine-no-days = Agrega al menos un día.
routine-add-day = Día
routine-day-edit = Editar el día
routine-day-empty = Este día todavía no tiene ejercicios.
routine-day-name-long = El nombre del día es demasiado largo.
routine-day-name = Nombre del día
routine-day-name-hint = Tirón
routine-day-exercises = { $count ->
    [one] { $count } ejercicio
   *[other] { $count } ejercicios
}
routine-remove-day = Quitar el día
routine-add-exercise = Agregar ejercicio
routine-add-from-pane = Elige ejercicios a la derecha para agregarlos a este día
routine-superset = Superserie
routine-drag = Arrastra para reordenar
routine-progression = Progresión
routine-progression-none = Sin progresión automática: ajustas las cargas tú.
routine-progression-double = +{ $step } al completar el rango alto en todas las series.
routine-progression-linear = +{ $step } cada sesión.
routine-progression-effort = La carga sigue el esfuerzo objetivo.
routine-impact = Impacto estimado · día { $day }
routine-impact-sets = { $sets } series
routine-impact-estimate = ≈ estimado
routine-impact-empty = Agrega ejercicios para ver qué músculos trabaja este día.
routine-saved = Rutina guardada
routine-discard-title = ¿Descartar los cambios?
routine-discard-body = Se pierde lo que cambiaste en esta rutina desde que la guardaste.
routine-discard = Descartar
routine-keep-editing = Seguir editando
routine-exercises = Ejercicios
routine-exercises-pick = Elige o crea una rutina para agregarle ejercicios.
routine-item-gone = Este ejercicio ya no está en la rutina
routine-item-sets = Series
routine-item-sets-unit = series
routine-item-reps-min = Reps desde
routine-item-reps-max = hasta
routine-item-rest = Descanso
routine-item-rest-none = sin fijar
routine-item-rest-unit = min:s
routine-effort = Esfuerzo objetivo
routine-effort-none = Ninguno
routine-effort-rir = RIR
routine-effort-rpe = RPE
routine-progression-kind-none = Ninguna
routine-progression-kind-double = Doble
routine-progression-kind-linear = Carga
routine-progression-kind-effort = Esfuerzo
routine-item-note = Nota
routine-item-note-hint = Pausa abajo, agarre neutro…
routine-item-note-long = La nota es demasiado larga.
routine-move-up = Subir
routine-move-down = Bajar
routine-group = Superserie con el siguiente
routine-ungroup = Separar la superserie
routine-remove-exercise = Quitar del día

## Abrir un enlace de rutina

routine-link-title = Abrir un enlace de rutina
routine-link-subtitle = Pega el enlace que te mandaron.
routine-link-field = Enlace
routine-link-hint = https://…/r/…
routine-link-invalid = Eso no parece un enlace de rutina.
routine-link-qr = Para un código QR, apunta la cámara del teléfono: el enlace abre Myos.
routine-link-open = Abrir
link-routine-see = Ver mis rutinas

## Compartir (R5)

share-title = Compartir rutina
share-gone-body = Puede que se haya eliminado en otro dispositivo.
share-sign-in-title = Inicia sesión para compartir
share-sign-in-body = Los enlaces los responde tu cuenta, así funcionan aunque este dispositivo esté apagado.
share-offline = Sin conexión: el enlace funciona cuando este dispositivo se sincronice.
share-explain = Crea un enlace: también se muestra como código QR. Quien lo tenga puede guardar la rutina.
share-what = Qué recibe
share-mode-copy = Una copia
share-mode-copy-body = La edita a su gusto; tus cambios no le llegan.
share-mode-follow = Seguir tu rutina
share-mode-follow-body = Recibe tus actualizaciones (ideal para entrenadores).
share-loads = Incluir mis pesos
share-privacy = Nunca se comparte tu historial ni tu cuerpo. El enlace se puede desactivar.
share-create = Crear enlace
share-qr-name = Código QR del enlace
share-qr-caption = Que lo escaneen con la cámara o con Myos.
share-copy = Copiar
share-copied = Enlace copiado
share-created-copy = Se muestra solo ahora: guárdalo o envíalo. Quien lo abra recibe una copia.
share-created-follow = Se muestra solo ahora: guárdalo o envíalo. Quien lo abra sigue tus actualizaciones.
share-send = Compartir enlace
share-another = Crear otro enlace
share-links = Enlaces creados
share-created-on = Creado { $date }
share-status-active = Activo
share-status-revoked = Desactivado
share-status-expired = Vencido
share-uses = { $uses ->
    [one] Lo usó { $uses } cuenta
   *[other] Lo usaron { $uses } cuentas
}
share-uses-of = { $uses } de { $max } usos
share-uses-loading = Contando usos…
share-uses-offline = Los usos se ven con conexión.
share-uses-failed = No se pueden leer los usos ahora.
share-limit-title = Límite
share-limit-none = Sin límite
share-limit = { $max ->
    [one] { $max } uso
   *[other] { $max } usos
}
share-revoke = Desactivar
share-revoke-title = ¿Desactivar este enlace?
share-revoke-body = Deja de funcionar para quien todavía no lo abrió. Las rutinas ya guardadas siguen con quien las guardó.

## Sesión en vivo y resumen con rutina

live-target = Objetivo: { $targets }
summary-routine-day = { $day }
summary-routine-sets = { $done } de { $planned } series
routine-weekdays-none = Sin días fijos: los días siguen en orden.
routine-weekdays-some = Se marcan en tu semana; otro día sigue el próximo en orden.
routine-col-exercise = Ejercicio
routine-col-sets = Series
routine-col-reps = Reps
routine-col-effort = Esfuerzo
routine-col-rest = Desc.
routines-add-import-desk = Importar CSV (Strong, Hevy)
exercise-add-to-routine = Agregar a rutina
exercise-add-to-routine-subtitle = { $name } va al final del día que elijas, 3 × 8–12.
exercise-add-to-routine-none-title = Todavía no tienes rutinas propias
exercise-add-to-routine-none-body = Las rutinas de un profesional o seguidas desde un enlace solo cambian cuando las cambia quien las hizo.
exercise-add-to-routine-new = Nueva rutina con este ejercicio
exercise-added-to-routine = Agregado a { $day } de { $routine }.
