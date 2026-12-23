## Mi plan (P1, DB6)

nav-plan = Mi plan
plan-title = Mi plan
plan-actions = Opciones del plan
plan-now = Ahora
plan-current-default = Entrenamiento habitual
plan-current-week = { $phase } · semana { $week } de { $weeks }
plan-current-detail = { $volume } · { $intensity }
plan-volume-at = Volumen al { $volume }
plan-volume-floor = Volumen mínimo para mantener
plan-volume-of-ranges = { $volume } de tus rangos
plan-volume-short = volumen { $volume }
plan-phase-calibration = Calibración
plan-phase-accumulation = Acumulación
plan-phase-deload = Descarga
plan-phase-intensification = Intensificación
plan-phase-taper = Puesta a punto
plan-phase-maintenance = Mantenimiento
plan-effect-calibration = tests de fuerza con margen
plan-effect-accumulation = volumen { $volume }
plan-effect-deload = volumen { $volume }, mismo peso
plan-effect-intensification = más peso, menos series
plan-effect-taper = volumen { $volume }, misma intensidad
plan-effect-maintenance = volumen mínimo, mismo peso
plan-intensity-calibration = tests guiados
plan-intensity-accumulation = intensidad moderada
plan-intensity-deload = mismo peso, menos series
plan-intensity-intensification = más peso, menos series
plan-intensity-taper = misma intensidad y frecuencia
plan-intensity-maintenance = mismo peso relativo
plan-phase-weeks = { $weeks ->
    [one] 1 sem · { $effect }
   *[other] { $weeks } sem · { $effect }
}
plan-event-detail = { $days } · { $kind }
plan-event-line = { $days } · { $priority }
plan-event-fight = Pelea
plan-event-race = Carrera
plan-event-competition = Competencia de fuerza
plan-event-match = Partido
plan-event-test = Prueba o examen
plan-event-travel = Viaje / vacaciones
plan-event-other = Otro
plan-priority-high = Principal
plan-priority-medium = Secundario
plan-priority-low = Sin cambios
plan-priority-high-body = Planificamos todo hacia esta fecha
plan-priority-medium-body = Solo bajamos la carga esa semana
plan-priority-low-body = Entrenamos como siempre; queda marcado en tu plan
plan-add-event = Agregar evento o competencia
plan-add-event-short = Agregar evento
plan-add-phase = Agregar fase
plan-no-events = Sin eventos por delante. Agrega una competencia o un viaje y Myos arma las semanas previas.
plan-effort-note = Si tu esfuerzo por serie sube dos semanas seguidas sin que suba el peso, Myos te sugiere adelantar la descarga. Tú decides.
plan-hidden = Hay fases o eventos de una versión más nueva de Myos que no se muestran aquí.
plan-empty-title = Todavía no tienes un plan
plan-empty-body = Un plan reparte tus semanas en fases: acumular, descargar, apretar y llegar fresco a una fecha. Agrega un evento y Myos te propone las fases, o arma una fase a mano.
plan-proposal-tag = Sugerencia de Myos
plan-proposal-accept = Aceptar
plan-proposal-adjust = Ajustar
plan-proposal-why = ¿Por qué?
plan-proposal-undo = Deshacer
plan-proposal-taper-title = { $weeks ->
    [one] Puesta a punto la última semana antes de { $event }
   *[other] Puesta a punto las últimas { $weeks } semanas antes de { $event }
}
plan-proposal-taper-short = { $weeks ->
    [one] Puesta a punto la última semana
   *[other] Puesta a punto las últimas { $weeks } semanas
}
plan-proposal-taper-body = Volumen al { $volume }: bajas las series y mantienes el peso y los días para llegar fresco. { $phases ->
    [one] Agrega 1 fase a tu plan.
   *[other] Agrega { $phases } fases a tu plan.
}
plan-proposal-taper-form = Volumen al { $volume }: bajas las series y mantienes el peso y los días para llegar fresco.
plan-proposal-trip-title = Mantenimiento durante { $event }
plan-proposal-trip-short = Mantenimiento durante el viaje
plan-proposal-trip-body = Mientras viajas alcanza con poco: una o dos sesiones cortas por semana conservan lo que ganaste.
plan-proposal-phase = { $phase } · { $days }
plan-proposal-adjust-weeks = Ajustar semanas
plan-proposal-weeks = Semanas de puesta a punto
plan-proposal-apply = Agregar estas fases a mi plan
plan-proposal-covered = Tu plan ya tiene fases hasta esta fecha: el evento queda marcado y no se agregan fases.
plan-subtitle = Hacia { $event } del { $day }
plan-subtitle-none = Tus fases y tus eventos
plan-events = Eventos
plan-next = Próximo: { $phase } · { $days }
plan-fact-volume = Volumen
plan-fact-intensity = Intensidad
plan-fact-ranges = Rangos del mapa
plan-fact-alerts = Alertas
plan-ranges-paused = en pausa
plan-ranges-normal = normales
plan-ranges-floor = mínimo para mantener
plan-ranges-scaled = al { $volume }
plan-alerts-paused = en pausa
plan-alerts-on = activas
plan-alerts-excess = solo excesos
plan-alerts-floor = solo el mínimo
plan-explain-calibration = Medimos cuánto levantas con margen; el mapa no compara contra rangos ni marca déficits.
plan-explain-accumulation = Volumen completo: el mapa compara contra tus rangos de siempre.
plan-explain-deload = Mismo peso, menos series. El mapa ajusta los rangos al { $volume } y no marca déficits esa semana.
plan-explain-intensification = Más peso y menos series: los rangos bajan al { $volume }.
plan-explain-taper = Bajas el volumen al { $volume } y mantienes el peso y los días para llegar fresco al evento.
plan-explain-maintenance = Lo mínimo para conservar fuerza y músculo: una o dos sesiones cortas por semana.
plan-bar = { $phase } · { $effect }
plan-today-mark = La línea marca hoy, { $day }; los trazos, el volumen planificado de cada semana.
plan-delete = Eliminar

## Fase

plan-phase-title = Fase
plan-phase-new = Nueva fase
plan-phase-kind = Tipo
plan-phase-from = Desde el { $day }
plan-phase-to = Hasta el { $day }
plan-phase-length = { $weeks ->
    [one] 1 semana
   *[other] { $weeks } semanas
}
plan-phase-volume = Volumen de la fase
plan-phase-ends-before = La fase termina antes de empezar.
plan-phase-delete = Eliminar fase
plan-phase-delete-title = ¿Eliminar la fase?
plan-phase-delete-body = { $phase } sale de tu plan. Lo que registraste esas semanas no cambia.
plan-phase-gone = Esta fase ya no está en tu plan.

## Evento (P2)

plan-event-new = Nuevo evento
plan-event-title = Evento
plan-event-name = Nombre
plan-event-kind = Tipo
plan-event-day = Fecha
plan-event-from = Desde
plan-event-to = Hasta
plan-event-priority = Prioridad
plan-event-trip-days = { $days ->
    [one] 1 día
   *[other] { $days } días
}
plan-event-coach-note = Si tienes entrenador, ve el evento y puede cambiar la propuesta.
plan-event-delete = Eliminar evento
plan-event-delete-title = ¿Eliminar el evento?
plan-event-delete-body = { $name } sale de tu plan. Las fases que agregaste para él se quedan; puedes borrarlas desde Mi plan.
plan-event-error-name = Ponle un nombre al evento.
plan-event-error-long = Usa como mucho { $max } caracteres.
plan-event-error-past = Esa fecha ya pasó: elige hoy o un día por delante.
plan-event-error-end = El viaje termina antes de empezar.
plan-event-error-trip = Un viaje puede durar como mucho { $days } días.
plan-in-today = hoy
plan-in-past = { $days ->
    [one] hace 1 día
   *[other] hace { $days } días
}
plan-in-days = { $days ->
    [one] mañana
   *[other] en { $days } días
}
plan-in-weeks = { $weeks ->
    [one] en 1 semana
   *[other] en { $weeks } semanas
}
plan-why-title = ¿Por qué una puesta a punto?
plan-why-body = Antes de un evento principal bajamos el volumen durante { $high } días y antes de uno secundario durante { $medium }: menos series, mismo peso y mismos días. Así llegas descansado sin perder lo que entrenaste.
plan-why-trip = En un viaje no hay puesta a punto: mantenemos lo mínimo hasta que vuelvas.
plan-why-source = Fuente: Bosquet y colaboradores, 2007, metaanálisis sobre puesta a punto (Med Sci Sports Exerc). Dos semanas con el volumen entre un 41 y un 60 % más bajo, sin cambiar intensidad ni frecuencia, dieron la mejor mejora del rendimiento.
date-long = { $weekday } { $day }

## Hoy en calibración y descarga (P3, P5, P6)

today-calibration-week = Calibración · semana { $week } de { $weeks }
today-calibration-title = Estamos conociendo tu cuerpo
today-calibration-body = { $weeks ->
    [one] Esta semana no comparamos contra rangos ni marcamos déficits. Medimos cuánto levantas con margen.
   *[other] Durante { $weeks } semanas no comparamos contra rangos ni marcamos déficits. Medimos cuánto levantas con margen.
}
today-calibration-strength = Fuerza
today-calibration-bodyweight = Con tu peso
today-calibration-count = { $done } de { $total }
today-calibration-tag = Test de hoy
today-calibration-test-title = Encuentra tu peso de trabajo
today-calibration-test-body = { $count ->
    [one] 1 ejercicio · te guiamos serie a serie
   *[other] { $count } ejercicios · te guiamos serie a serie
}
today-calibration-done-title = Tests de hoy listos
today-calibration-done-body = Ya tienes los pesos de hoy. Mañana siguen los que faltan, o entrena como siempre.
today-calibration-none-title = Elige qué medir
today-calibration-none-body = Medimos los ejercicios de tu rutina. Como todavía no tienes una, elige un ejercicio de la biblioteca.
today-calibration-pick = Elegir ejercicio
today-calibration-start = Empezar test
today-calibration-skip = ¿Ya entrenas seguido? Saltar calibración
today-deload-tag = Semana de descarga
today-taper-tag = Puesta a punto
today-reduced-title = Bajamos el volumen al { $volume }
today-deload-body = Mismo peso, menos series. Los rangos del mapa se ajustan esta semana: no verás déficits por entrenar menos.
today-taper-body = Menos series con el mismo peso y los mismos días, para llegar fresco a tu evento. El mapa no marca déficits por entrenar menos.
today-routine-day-tag = Tu rutina · día { $day }
today-deload-day = { $day } · versión descarga
today-taper-day = { $day } · versión puesta a punto
today-day-heading = Día { $letter } · { $name }
today-reduced-was = { $target } (antes { $sets })
today-routine-tag = Tu rutina · { $routine }

## ¿Cómo llegas?

check-in-title = ¿Cómo llegas?
check-in-subtitle = Tu energía y tu dolor muscular de hoy quedan en tu registro diario.
check-in-body = Anota tu energía y tu dolor muscular de hoy.
check-in-answered = Energía { $energy } de 5 · dolor { $soreness } de 5
check-in-tell = Contar
check-in-change = Cambiar
check-in-energy = Energía
check-in-energy-1 = Agotado
check-in-energy-2 = Bajo
check-in-energy-3 = Normal
check-in-energy-4 = Bien
check-in-energy-5 = A tope
check-in-soreness = Dolor muscular
check-in-soreness-1 = Nada
check-in-soreness-2 = Poco
check-in-soreness-3 = Algo
check-in-soreness-4 = Bastante
check-in-soreness-5 = Mucho

## Test de calibración (P4)

library-calibrate-title = Elige qué medir
calibration-title-strength = Test de fuerza
calibration-title-reps = Test con tu peso
calibration-position = { $number } de { $total }
calibration-explain-load = Elige un peso con el que puedas hacer { $reps } repeticiones dejando { $rir } en reserva (podrías hacer { $possible }, pero paras en { $reps }).
calibration-explain-reps = Haz repeticiones hasta que te queden { $rir } en reserva y anota cuántas hiciste.
calibration-how = Cómo se hace
calibration-attempts = Intentos
calibration-attempt-number = Intento { $number }
calibration-rir-question = ¿Cuántas más podrías haber hecho?
calibration-rir-more = { $rir }+
calibration-record = Guardar intento
calibration-feel-easy = Muy fácil (podías { $reps }+)
calibration-feel-light = Fácil (podías { $reps })
calibration-feel-target = Justo en el objetivo
calibration-feel-hard = Exigente (podías { $reps })
calibration-feel-limit = Al límite
calibration-result-load = Peso de trabajo estimado
calibration-result-value = { $load } · 1RM ≈ { $max }
calibration-result-unknown = Muy lejos del fallo para estimarlo
calibration-result-reps = Tus repeticiones con margen
calibration-result-reps-value = { $reps } con { $rir } en reserva
calibration-hint-easy = Fue muy fácil: sube el peso y haz otro intento.
calibration-hint-limit = Llegaste al fallo: en tus series usa un poco menos que este peso.
calibration-next = Siguiente ejercicio
calibration-finish = Terminar
calibration-skip-exercise = Saltar este ejercicio
calibration-skip = Saltar calibración
calibration-close = Cerrar
