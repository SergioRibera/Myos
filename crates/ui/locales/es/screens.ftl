## Acciones comunes

action-back = Atrás
action-cancel = Cancelar
action-continue = Continuar
action-done = Listo
action-retry = Reintentar
action-save = Guardar
action-see = Ver
action-see-all = Ver todo
action-skip = Omitir
state-failed-title = Algo salió mal

## Navegación

nav-today = Hoy
nav-map = Mapa
nav-progress = Progreso
nav-me = Yo
nav-register = Registrar
nav-context = Personal

## Músculos

muscle-neck = Cuello
muscle-trapezius = Trapecio
muscle-front-deltoids = Deltoides frontal
muscle-rear-deltoids = Deltoides posterior
muscle-lateral-deltoids = Deltoides lateral
muscle-chest = Pecho
muscle-biceps = Bíceps
muscle-triceps = Tríceps
muscle-forearms = Antebrazos
muscle-abs = Abdominales
muscle-obliques = Oblicuos
muscle-upper-back = Dorsales
muscle-lower-back = Lumbares
muscle-glutes = Glúteos
muscle-abductors = Abductores
muscle-adductors = Aductores
muscle-quadriceps = Cuádriceps
muscle-hamstrings = Isquios
muscle-calves = Gemelos
muscle-soleus = Sóleo

## Rangos

range-within = en rango
range-none = sin rango aún
range-to-go = { $count ->
    [one] falta { $count }
   *[other] faltan { $count }
}
range-to-go-short = { $count ->
    [one] falta { $count }
   *[other] faltan { $count }
}

## Objetivos, niveles, fases, tipos

goal-hypertrophy = Ganar músculo
goal-hypertrophy-detail = Más volumen en todos los grupos
goal-strength = Ganar fuerza
goal-strength-detail = Más peso, menos repeticiones
goal-fat-loss = Perder grasa
goal-fat-loss-detail = Mantener fuerza, sumar cardio
goal-endurance = Resistencia
goal-endurance-detail = Aguantar más, recuperar antes
goal-performance = Rendimiento
goal-performance-detail = Correr, nadar o un deporte
goal-health = Salud general
goal-health-detail = Moverte y estar en forma
goal-recomposition = Recomposición
goal-recomposition-detail = Perder grasa y ganar músculo
goal-recomposition-guidance = Las mismas series que para ganar músculo, con un déficit chico: hasta { $deficit } kcal por día, bajar hasta un { $loss } % de tu peso por semana y de { $protein_min } a { $protein_high } g de proteína por kg al día. Son estimaciones, no un plan de alimentación.
level-beginner = Principiante
level-beginner-detail = Menos de 1 año
level-intermediate = Intermedio
level-intermediate-detail = 1 a 3 años constante
level-advanced = Avanzado
level-advanced-detail = Más de 3 años, técnica sólida
phase-calibration = calibración
phase-accumulation = acumulación
phase-deload = descarga
phase-intensification = intensificación
phase-taper = afinamiento
phase-maintenance = mantenimiento
kind-strength = Fuerza
kind-strength-detail = Series, peso, esfuerzo
kind-cardio = Cardio
kind-cardio-detail = Distancia, ritmo, FC
kind-calisthenics = Calistenia
kind-calisthenics-detail = Reps, tiempo, lastre
kind-swim = Natación
kind-swim-detail = Metros, estilo, ritmo

## Equipo

equipment-barbell = Barra
equipment-dumbbell = Mancuernas
equipment-kettlebell = Kettlebell
equipment-cable = Poleas
equipment-machine = Máquinas
equipment-bands = Bandas elásticas
equipment-medicine-ball = Balón medicinal
equipment-exercise-ball = Fitball
equipment-ez-bar = Barra Z
equipment-foam-roller = Rodillo
equipment-pull-up-bar = Barra de dominadas
equipment-bench = Banco
equipment-pool = Piscina
equipment-other = Otro
equipment-none = Sin equipo

## Hoy

today-greeting = Hola
today-empty-body = Registra una sesión y tu semana aparece aquí.
today-start-session = Empezar sesión
today-first-session = Empezar primera sesión
today-resume-session = Volver a tu sesión
today-last-session = Última sesión
today-log-past = o registra algo que ya hiciste
week-strip-title = Tu semana
week-title = Tu semana muscular
week-subtitle = Volumen por músculo vs. tu rango
week-goal = del objetivo
week-goal-sets = { $done }/{ $wanted } series
week-goal-summary = { $done } de { $wanted } series hacia los mínimos de la semana
week-see-map = Ver mapa completo
week-day-trained = { $day }, entrenaste
week-day-empty = { $day }, sin registro
week-day-planned = { $day }, día de tu rutina
first-map-title = Tu mapa está vacío
first-map-body = Registra tu primera sesión y verás qué músculos se encienden.
first-map-import = Importar historial
first-map-import-note = Desde Apple Salud o Health Connect

## Sugerencias y "¿por qué?"

suggestion-deficit = { $muscle }: por debajo de tu rango
suggestion-excess = { $muscle }: por encima de tu rango
suggestion-spike = { $muscle }: un salto grande esta semana
suggestion-frequency-muscle = { $muscle }: cada cuánto lo entrenas
suggestion-volume = Volumen semanal
suggestion-frequency = Cada cuánto entrenas
suggestion-imbalance = Grupos desequilibrados
suggestion-deload = Toca una semana más liviana
suggestion-exercise = Un ejercicio para probar
suggestion-intensity = Cargas frente a tu plan
suggestion-newer = Una versión más nueva de Myos escribió esta sugerencia. Actualiza la app para leerla.
why-title = ¿Por qué esta sugerencia?
why-open = ¿Por qué esto?
why-not-for-me = No aplica a mí
why-understood = Entendido
why-gone = Esta sugerencia ya fue respondida.
why-disclaimer = Estimación según tu registro y rangos de referencia. No reemplaza a un profesional de la salud.
why-explanation-title = Lo que vimos
why-logged-title = Lo que registraste
why-logged = { $volume } series esta semana.
why-logged-estimated = { $volume } series esta semana; { $estimated } estimadas por cardio o natación.
why-range-title = Tu rango
why-range = De { $min } a { $upper } series por semana para tu objetivo.
why-basis-title = De dónde sale la regla
why-basis-evidence = Metaanálisis, ensayos y consensos.
why-basis-derived = Lectura de Myos de la evidencia, convertida en un número.
why-basis-conventional = Práctica habitual de entrenadores, sin un ensayo detrás.
why-basis-unknown = No registrado.
why-confidence-title = Qué tan seguros estamos
why-confidence-high = Alta: los números detrás están completos.
why-confidence-moderate = Media: una parte es estimada.
why-confidence-low = Baja: tómalo como una pista.
why-dismiss-injury = Tengo una lesión
why-dismiss-elsewhere = Lo entrené en otro lado
why-dismiss-not-goal = No es mi objetivo
why-below-min = { $muscle } recibió unas { $volume } series esta semana. Para { $goal }, los estudios suelen ver progreso desde unas { $min } series.
why-below-min-indirect = { $muscle } trabaja sobre todo en otros ejercicios ({ $volume } series esta semana) y esas cuentan la mitad. Con poco trabajo directo suele bastar.
why-above-upper = { $muscle } recibió { $volume } series, por encima de las { $upper } que aún suelen sumar.
why-strength-above-upper = Para fuerza, { $muscle } recibió { $volume } series, más de las { $upper } que suelen ayudar.
why-well-above-upper = { $muscle } saltó a { $volume } series desde { $previous } la semana pasada.
why-phase-above-upper = En esta fase de { $phase }, { $muscle } recibió { $volume } series, por encima de las { $upper } previstas.
why-spike = { $muscle } recibió { $volume } series, muy por encima de tus { $average } habituales.
why-balance = { $pair }: { $first } frente a { $second } series esta semana.
why-quads-hamstrings = Isquios { $hamstrings } series frente a cuádriceps { $quadriceps }: la rodilla carga la diferencia.
why-left-right-volume = Un lado hizo { $percent } más que el otro.
why-left-right-strength = Un lado levanta { $percent } más que el otro.
why-session-ceiling = { $volume } series de { $muscle } en una sesión: pasadas unas diez, lo extra suma poco.
why-strength-session-sets = { $count ->
    [one] { $count } serie por sesión es poco para fuerza.
   *[other] { $count } series por sesión es poco para fuerza.
}
why-strength-frequency = { $count ->
    [one] { $count } sesión de fuerza esta semana.
   *[other] { $count } sesiones de fuerza esta semana.
}
why-health-frequency = { $count ->
    [one] Fuerza { $count } día esta semana; se recomiendan dos o más.
   *[other] Fuerza { $count } días esta semana; se recomiendan dos o más.
}
why-sessions-for-target = Llegar a { $target } series de { $muscle } lleva unas { $needed } sesiones; hiciste { $sessions }.
why-taper-intensity = Las cargas bajaron en { $dropped } de { $compared } ejercicios durante el afinamiento.
why-deload-due = { $count ->
    [one] { $count } semana en la fase: una semana más liviana puede ayudar.
   *[other] { $count } semanas en la fase: una semana más liviana puede ayudar.
}
why-effort-rising = Las series se sienten más duras con el mismo peso en { $rising } de { $compared } ejercicios. Una semana más liviana puede ayudar.
pair-horizontal = Empuje frente a tirón
pair-deltoids = Deltoides frontal frente a posterior
pair-vertical = Press sobre la cabeza frente a dominadas
pair-quads-hamstrings = Cuádriceps frente a isquios
pair-trunk = Abdominales frente a lumbares
tag-deficit = Déficit
tag-excess = Exceso
tag-imbalance = Desequilibrio
tag-deload = Descarga
tag-exercise = Ejercicio
tag-frequency = Frecuencia
tag-intensity = Intensidad

## Mapa y qué te falta

map-title = Mapa
map-front = Frente
map-back = Espalda
map-flip = Girar
map-tap-hint = Elige un músculo para ver detalle. Los que solo ayudan en un ejercicio también suman, pero menos.
map-ranges = Series / semana · rango
map-see-missing = Ver qué te falta
map-deficits = { $count ->
    [one] { $count } déficit
   *[other] { $count } déficits
}
map-empty-title = Sin registros en este período
map-empty-body = Tus primeras sesiones llenan el mapa. Los déficits aparecen cuando termina la semana.
map-empty-action = Registrar una sesión
period-week = Semana
period-month = Mes
period-three-months = 3 meses
legend-volume = volumen
legend-excess = exceso
legend-deficit = déficit
missing-title = Qué te falta
missing-subtitle = { $count ->
    [one] { $count } sugerencia para tu semana · tú decides
   *[other] { $count } sugerencias para tu semana · tú decides
}
missing-suggested = Sugerencias
missing-exercises-for = Ver ejercicios para este músculo
missing-empty-title = Todavía no hay con qué comparar
missing-empty-body = Myos necesita una semana de entrenamiento para saber qué te falta. Mientras, registra lo que haces.
missing-empty-action = Registrar una sesión
missing-empty-note = Elige un objetivo para tener rangos con qué comparar.
missing-disclaimer = Estimación según tu registro y rangos de referencia. No reemplaza a un profesional de la salud.

## Detalle de músculo

muscle-this-week = series esta semana
muscle-status-deficit = Déficit · { $diff }
muscle-status-excess = Exceso · { $diff }
muscle-range = Rango { $min }–{ $upper }
muscle-range-source = según tu objetivo
muscle-estimated = ≈ { $count } estimadas
muscle-estimated-short = ≈ estimado
muscle-sides = Izquierda { $left } · derecha { $right }
muscle-weeks = Últimas 8 semanas
muscle-weeks-summary = Series por semana en las últimas ocho semanas
muscle-sources = De dónde viene
muscle-no-sources = Nada lo entrenó esta semana.
muscle-see-exercises = Ver ejercicios sugeridos
muscle-empty-title = Sin datos de este músculo
muscle-empty-body = Registra una sesión y aparece aquí.
sets-count = { $count ->
    [one] { $count } serie
   *[other] { $count } series
}
unit-sets = series
unit-meters = m
unit-yards = yd
unit-minutes = min

## Registro

register-title = ¿Qué hiciste?
register-subtitle = Todo va al mismo historial. Funciona sin conexión.
register-recent = Recientes
register-recent-detail = { $day } · { $count ->
    [one] { $count } ejercicio
   *[other] { $count } ejercicios
}
register-repeat = Repetir
register-import = Importar de Apple Salud o Health Connect
live-title = Sesión
live-minimize = Minimizar la sesión
live-finish = Terminar
live-finish-title = ¿Terminar la sesión?
live-finish-body = { $count ->
    [one] { $count } serie registrada. Puedes agregar o editar series después.
   *[other] { $count } series registradas. Puedes agregar o editar series después.
}
live-offline = Sin conexión · se guarda en este dispositivo
live-exercise-of = Ejercicio { $current } de { $total }
live-exercise-overline = Ejercicio { $current } de { $total }
live-how = Cómo
live-weight = Peso
live-ballast = Peso extra
live-reps = Reps
live-reps-unit = reps
live-time = Tiempo
live-distance = Distancia
live-rir = Repeticiones que te quedaban
live-rpe = Esfuerzo (RPE)
live-superset = Alternar con otro ejercicio
live-set-done = Serie hecha
live-save-set = Guardar serie
live-delete-set = Borrar serie
live-add-exercise = Agregar ejercicio
live-previous = Anterior
live-next = Siguiente
live-empty-title = Agrega tu primer ejercicio
live-empty-body = Busca en la biblioteca o elige uno para un músculo.
live-none-title = No hay una sesión en curso
live-none-body = Se terminó o se borró. Empieza otra cuando quieras.
sets-col-set = Serie
sets-col-previous = Anterior
sets-col-reps = Reps
sets-col-result = Resultado
sets-col-rir = Quedaban
sets-col-rpe = RPE
set-reps-only = { $count ->
    [one] { $count } rep
   *[other] { $count } reps
}
set-empty = Sin datos
side-left = Izquierda
side-right = Derecha
stroke-freestyle = Libre
stroke-backstroke = Espalda
stroke-breaststroke = Pecho
stroke-butterfly = Mariposa
rest-label = Descanso
rest-done = Descanso terminado
rest-skip = Saltar descanso
rest-alarm-title = Descanso terminado
rest-alarm-body = Hora de la siguiente serie.
edit-set-title = Editar serie

## Resumen

summary-overline = Sesión guardada
summary-headline-in-range = { $muscle } vuelve a su rango
summary-headline-sets = { $count ->
    [one] { $count } serie registrada
   *[other] { $count } series registradas
}
summary-duration = duración
summary-sets = series
summary-volume = volumen
summary-done = Listo
summary-see-sets = Ver y editar las series
summary-new-record = Nuevo récord
summary-record-delta = { $delta } vs. { $when }
summary-more-records = { $count ->
    [one] Un récord más
   *[other] { $count } récords más
}
summary-feeling = ¿Cómo te sentiste?
feeling-light = Liviano
feeling-good = Bien
feeling-hard = Duro
feeling-at-limit = Al límite
session-feeling = Sensación: { $feeling }
summary-empty-title = Esta sesión no tiene series
summary-empty-body = No se registró nada en ella.
record-one-rep-max = Mejor 1RM estimado
record-heaviest-for-reps = Más peso a { $count ->
    [one] { $count } rep
   *[other] { $count } reps
}
record-most-reps-at = Más reps con { $load }
record-session-volume = Más volumen en una sesión
record-most-reps = Más reps
record-longest-hold = Isometría más larga
record-longest-distance = Mayor distancia
record-longest-duration = Sesión más larga
record-fastest-pace = Mejor ritmo

## Progreso e historial

progress-title = Progreso
progress-one-rep-max = 1RM estimado
progress-chart = 1RM estimado a lo largo del tiempo
progress-records = Récords
progress-sessions = Sesiones
progress-empty-title = Todavía no hay historial
progress-empty-body = Tu fuerza y tus récords aparecen aquí cuando registres.
progress-empty-note = Cada ejercicio estima su 1RM a partir de tus series.
history-title = Historial
session-detail-summary = { $count ->
    [one] { $count } serie · elige una para editarla
   *[other] { $count } series · elige una para editarla
}
session-delete = Borrar sesión
session-delete-title = ¿Borrar esta sesión?
session-delete-body = Sus series dejan de contar para tu semana. No se puede deshacer.
session-gone-title = No encontramos la sesión
session-gone-body = Se borró, quizás en otro dispositivo.

## Biblioteca y ejercicio

library-title = Biblioteca de ejercicios
library-add-title = Agregar ejercicio
library-search = Buscar ejercicios
library-my-equipment = Mi equipo
library-for-muscle = Para tus { $muscle }
library-count = { $count ->
    [one] { $count } ejercicio
   *[other] { $count } ejercicios
}
library-more = { $count ->
    [one] { $count } más: afina la búsqueda para verlo
   *[other] { $count } más: afina la búsqueda para verlos
}
library-add = { $count ->
    [one] Agregar { $count } ejercicio
   *[other] Agregar { $count } ejercicios
}
library-none-title = Ningún ejercicio coincide
library-none-body = Prueba otras palabras o menos filtros.
library-clear = Quitar filtros
library-no-catalog-body = El catálogo de ejercicios se está instalando. Estará listo en un momento.
exercise-unnamed = Ejercicio sin nombre
exercise-tab-muscles = Músculos
exercise-tab-history = Tu historial
exercise-primary = Músculos principales
exercise-secondary = También trabaja
exercise-kind = Tipo
exercise-equipment = Equipo
exercise-level = Nivel
exercise-unknown = Este dispositivo todavía no conoce este ejercicio. Sus músculos aparecen cuando el catálogo se sincronice.
exercise-variants = Variantes según tu equipo
exercise-add-to-session = Agregar a la sesión
exercise-start-with = Empezar una sesión con él
exercise-history-empty-title = Todavía no lo hiciste
exercise-history-empty-body = Tus récords y tu 1RM estimado aparecen aquí después de tus primeras series.
exercise-gone-title = No encontramos el ejercicio
exercise-gone-body = Puede que se haya quitado del catálogo.
exercise-tab-how = Cómo se hace
movement-pause = Pausar el movimiento de { $name }
movement-play = Reproducir el movimiento de { $name }
movement-front = Frente
movement-side = Lado
movement-back = Espalda
technique-update-title = Los pasos llegan con una actualización
technique-update-body = El catálogo de ejercicios de este dispositivo es anterior a las instrucciones paso a paso. Aparecen aquí cuando se actualice.
technique-none-title = Sin instrucciones para este ejercicio
technique-none-body = El catálogo todavía no trae pasos para este ejercicio. Sus músculos y tu historial siguen disponibles.
technique-in-english = Por ahora estos pasos están solo en inglés.
technique-source = Fuente: free-exercise-db
technique-source-translated = Fuente: free-exercise-db, traducido por Myos
technique-guide = Cómo se hace
technique-steps = Pasos
technique-last-time = Tu última vez
technique-swap = Cambiar
technique-swap-title = Cambiar por
technique-swap-none = No hay variantes para tu equipo.
technique-open-detail = Ver ficha

## Yo

me-title = Yo
me-weight = Peso
me-weigh = Pesar
me-weight-more = { $count ->
    [one] Registra { $count } pesaje más para ver la tendencia.
   *[other] Registra { $count } pesajes más para ver la tendencia.
}
me-weight-trend = Tendencia { $weight }
me-account = Cuenta
me-sign-in = Crear cuenta o entrar
me-sharing = Compartes con
me-sharing-empty-title = No compartes datos con nadie
me-sharing-empty-body = Si un entrenador o nutricionista te invita, verás la solicitud aquí y eliges qué compartir.
weigh-in-title = Pesaje
weigh-in-subtitle = Se guarda cifrado en este dispositivo.
weigh-in-failed = No se pudo guardar el peso. Inténtalo de nuevo.
appearance-title = Apariencia
appearance-subtitle = Claro, oscuro o según el sistema.

## Cuenta

sign-in-title = Tu cuenta
sign-in-subtitle = Sincroniza entre dispositivos y comparte con tus profesionales.
sign-in-optional = Myos funciona sin cuenta y sin conexión.
sign-in-email-heading = O con tu correo
sign-in-email = Correo
sign-in-email-hint = tu@ejemplo.com
sign-in-send-code = Enviarme un código
sign-in-code = Código
sign-in-code-hint = Los 8 caracteres que te enviamos, como K7QM-2XPA
sign-in-verify = Entrar
sign-in-mismatch = Este dispositivo tiene datos de otra cuenta. Cierra la sesión de esta cuenta para conservarlos, exporta una copia o bórralos para continuar.
sign-in-erase-continue = Borrar y continuar
sign-in-keep-data = Cerrar sesión y conservar los datos
sign-in-export-first = Exportar una copia antes
sign-in-erase-title = ¿Borrar los datos de la otra cuenta?
sign-in-erase-body = Se borra todo lo de la otra cuenta en este dispositivo. Lo que nunca se sincronizó no se puede recuperar.
sign-in-code-sent-to = Enviamos un código a { $email }.
sign-in-resend = Enviar el código de nuevo
sign-in-other-email = Usar otro correo
sign-in-code-locked = Demasiados intentos con este código. Pide uno nuevo.
reauth-title = Confirma que eres tú
reauth-body = Vuelve a iniciar sesión con Google o Apple, o con un código enviado a una de tus direcciones. Después se hace el cambio.
reauth-email = Una de tus direcciones
reauth-confirm = Confirmar

## Enlaces

link-routine-title = Rutina compartida
link-invitation-title = Invitación
link-org-title = Unirte a una organización
link-offline-title = Estás sin conexión
link-offline-body = Abrir un enlace necesita conexión. Reintenta cuando vuelvas a estar en línea.
link-sign-in-title = Entra para continuar
link-sign-in-body = Este enlace necesita tu cuenta.
link-routine-copy = Copia
link-routine-follow = Seguir
link-routine-detail = { $days ->
    [one] { $days } día
   *[other] { $days } días
} · { $exercises ->
    [one] { $exercises } ejercicio
   *[other] { $exercises } ejercicios
}
link-routine-loads = Incluye las cargas.
link-routine-no-loads = Las cargas las pones tú.
link-routine-save = Guardar una copia
link-routine-follow-action = Seguir la rutina
link-routine-saved = Rutina guardada
link-routine-saved-body = Ya está en tus rutinas.
link-invitation-from = { $name }, { $kind }
link-invitation-from-org = { $name }, { $kind } en { $org }
link-invitation-body = Quiere seguir tu entrenamiento. Tú eliges qué compartir y puedes dejar de hacerlo cuando quieras.
link-invitation-share = Qué compartes
link-invitation-cycle = Los datos del ciclo se comparten solo si los activas arriba.
link-invitation-cycle-limited = Solo el estado de hoy (período o no)
link-invitation-cycle-full = Todos los registros del ciclo
link-invitation-accept = Compartir y aceptar
link-invitation-revocable = Puedes revocar el acceso cuando quieras.
link-invitation-accepted = Invitación aceptada
link-invitation-accepted-body = Ahora ve lo que elegiste compartir.
link-org-body = Te invitaron a unirte a un gimnasio o equipo como parte del staff.
link-org-join = Unirme
link-org-joined = Te uniste
link-org-joined-body = La organización aparece en tu panel profesional.
grant-training = Entrenamiento
grant-body = Cuerpo
grant-diet = Alimentación
grant-wellbeing = Bienestar
grant-cycle = Ciclo
pro-trainer = entrenador
pro-nutritionist = nutricionista
pro-other = profesional

## Bienvenida

welcome-title = Mira qué músculos estás trabajando.
welcome-body = Registra fuerza, cardio, calistenia y natación. Myos te muestra el impacto en cada músculo y qué te falta.
welcome-start = Empezar
welcome-have-account = Ya tengo cuenta
welcome-offline = Funciona sin cuenta y sin conexión.
welcome-not-medical = Myos da estimaciones, no consejo médico.
onboarding-step-of = Paso { $current } de { $total }
onboarding-keys-hint = Enter para continuar · Esc para volver
onboarding-goal-title = ¿Qué buscas?
onboarding-goal-subtitle = Define tus rangos de volumen. Puedes cambiarlo cuando quieras.
onboarding-training-title = ¿Qué entrenas?
onboarding-training-subtitle = Elige todo lo que hagas.
onboarding-days = Días por semana
onboarding-level = Nivel
onboarding-start-title = ¿Cómo vienes?
onboarding-start-subtitle = Así sabemos si empezar midiendo o directo con tu plan.
start-continuous = Entreno seguido
start-continuous-detail = 3 o más meses sin parar
start-returning = Hace meses que no entreno
start-returning-detail = Arranco de nuevo
start-beginner = Nunca entrené
start-beginner-detail = Empiezo de cero
start-injury = Vuelvo de una lesión
start-injury-detail = Quiero ir con cuidado
start-calibration-title = Empezamos con 2 semanas de calibración
start-calibration-body = Tests guiados para saber cuánto levantas y aguantas. Mientras tanto no marcamos déficits.
start-calibration-injury = Tests guiados para saber cuánto levantas y aguantas. Mientras tanto no marcamos déficits. Con lesión, consulta antes a un profesional.
onboarding-equipment-title = ¿Con qué entrenas?
onboarding-equipment-subtitle = Solo te sugerimos ejercicios que puedas hacer.
onboarding-equipment-gym = Gimnasio completo
onboarding-equipment-barbell = Barra y discos
onboarding-equipment-machines = Máquinas
onboarding-equipment-note = ¿Entrenas en varios lugares? Después puedes crear perfiles de equipo (casa, gimnasio, viaje) y elegirlo al empezar.
onboarding-equipment-profile = Mi equipo
onboarding-body-title = Tu cuerpo
onboarding-body-subtitle = Opcional. Afina tus rangos y el cálculo de calorías.
onboarding-body-weight = Peso ({ $unit })
onboarding-body-weight-hint = 78,4
onboarding-body-height = Altura (cm)
onboarding-body-height-hint = 178
onboarding-body-year = Año de nacimiento
onboarding-body-year-hint = 1994
onboarding-body-year-error = Revisa el año: Myos es para mayores de 16.
onboarding-body-sex = Sexo para estimar rangos
sex-female = Mujer
sex-male = Hombre
sex-other = Prefiero no decir
onboarding-body-private = Se guarda cifrado en este dispositivo. Solo se comparte si tú lo autorizas.
onboarding-connect-title = Trae lo que ya mediste
onboarding-connect-subtitle = Importa entrenamientos de tu reloj o apps. Así el mapa no empieza vacío.
connect-health = Salud
connect-health-detail = Entrenos, peso y sueño que ya están en tu teléfono
connect-health-connecting = Conectando e importando tus datos…
connect-health-connected = Conectado. Tus datos ya están en Myos.
connect-health-refused = No diste acceso, así que no importamos nada.
connect-health-refused-help = Si el permiso ya no aparece al reintentar, actívalo desde Health Connect: Permisos de apps, Myos.
connect-health-failed = No pudimos conectar. Tus datos siguen como estaban.
connect-health-start = Conectar
connect-health-open = Abrir Health Connect
connect-install = Instalar
connect-update = Actualizar
connect-notifications = Recordatorios
connect-notifications-detail = Cada mañana a las { $time }, cómo amaneciste
connect-notifications-on = Activados. Cámbialos en Ajustes.
connect-notifications-more = También te preguntamos cómo te sentiste si terminas un entrenamiento y no lo cuentas. Las horas se cambian en Ajustes, Notificaciones.
connect-allow = Permitir
connect-done = Listo
connect-privacy = Pedimos permiso solo para leer entrenamientos, distancia y frecuencia cardíaca, y para escribir el peso que registres. Nunca publicamos nada.
onboarding-see-map = Ver mi mapa

## Rutina para empezar (E1)
starter-overline = PARA EMPEZAR
starter-title = { $split } · { $level }
starter-body = Armada con tu objetivo y tu equipo.
starter-minutes = ≈ { $minutes } min
starter-exercises = { $count ->
    [one] { $count } ejercicio
   *[other] { $count } ejercicios
}
starter-equipment-more = { $first } +{ $count }
starter-split-full-body = Cuerpo completo
starter-split-upper-lower = Torso y pierna
starter-split-five = Cinco días divididos
starter-focus-full-body = Cuerpo completo
starter-focus-upper = Torso
starter-focus-lower = Pierna
starter-focus-push = Empuje
starter-focus-pull = Tirón
starter-focus-legs = Piernas
starter-routine-name = Para empezar · { $split }
starter-day = Día { $number } · { $name }
starter-sets-reps = { $sets } × { $min }–{ $max }
starter-sets-reps-fixed = { $sets } × { $reps }
starter-rest = Descanso { $rest }
starter-sheet-title = Rutina para empezar
starter-sheet-subtitle = { $title } · ≈ { $minutes } min por sesión
starter-sheet-created = { $name } · ≈ { $minutes } min por sesión · en tus rutinas
starter-missing = Con tu equipo no hay ejercicio para: { $slots }. Agrega equipo para completarla.
starter-assumed-days = No nos dijiste cuántos días entrenas, así que la armamos para 3.
starter-estimate = Las series, repeticiones, descansos y la duración son un punto de partida estimado. Ajústalos a cómo te sientas.
starter-create = Crear rutina
starter-create-failed = No pudimos guardar la rutina. Intenta de nuevo.
starter-start = Empezar día 1
starter-created-overline = TU RUTINA
starter-created-body = { $days ->
    [one] { $days } día por semana, guardada en tus rutinas.
   *[other] { $days } días por semana, guardada en tus rutinas.
}
starter-nothing-fits = Ningún ejercicio del catálogo sirve con tu equipo para una rutina inicial. Igual puedes registrar lo que hagas.
starter-gone = No hay una rutina para empezar que mostrar.
starter-slot-squat = sentadilla
starter-slot-hinge = bisagra de cadera
starter-slot-horizontal-push = press
starter-slot-vertical-push = press sobre la cabeza
starter-slot-horizontal-pull = remo
starter-slot-vertical-pull = jalón
starter-slot-lunge = zancada
starter-slot-hip-thrust = empuje de cadera
starter-slot-leg-curl = curl femoral
starter-slot-calves = pantorrillas
starter-slot-lateral-raise = elevación lateral
starter-slot-rear-delts = deltoides posterior
starter-slot-biceps = bíceps
starter-slot-triceps = tríceps
starter-slot-core = abdomen
exercise-role-share = { $role } · { $share }
exercise-role-primary = principal
exercise-role-secondary = secundario
exercise-role-stabilizer = estabiliza
exercise-needs = { $kind } · { $equipment }
progress-subtitle = Fuerza, cuerpo y récords
progress-exercises = Ejercicios
progress-row-1rm = 1RM { $value }
progress-desk-title = { $exercise } · 1RM estimado
progress-window-8w = 8 sem
progress-window-6m = 6 meses
progress-window-all = Todo
progress-change = { $change } · { $window }
progress-window-few = No hay estimaciones suficientes en este período para ver una tendencia.
welcome-desk-title = Tu entrenamiento, músculo por músculo
first-steps-title = Para sacarle provecho
first-steps-body = Completa tu cuerpo
first-steps-body-detail = Edad, altura y un pesaje
first-steps-routine = Elige o crea una rutina
first-steps-routine-detail = O pídele una a tu entrenador
first-steps-health = Conecta tu app de salud
first-steps-health-detail = Para no cargar dos veces
first-steps-diet = Configura tu alimentación
first-steps-diet-detail = Rápida o detallada
first-steps-count = { $done } de { $total } · lo puedes hacer cuando quieras
legend-title = Leyenda
legend-level-0 = sin trabajo
legend-level-1 = bajo
legend-level-2 = medio
legend-level-3 = en rango
map-desk-title = Volumen por músculo
map-alerts = { $count ->
    [one] 1 alerta
   *[other] { $count } alertas
}
map-nothing-missing = No falta nada esta semana.
map-no-sessions = No hay sesiones en los últimos dos meses.
map-log-session = Registrar sesión
map-hover-hint = Pasa el cursor sobre un músculo para ver series y rango; un clic abre el detalle
map-hover-sets-range = { $sets } series · rango { $min }–{ $upper }
map-hover-sets = { $sets } series · todavía sin rango
map-groups-title = Series por semana
map-group-push = Empuje
map-group-pull = Tirón
map-group-legs = Piernas
map-week-label = S{ $n }
map-groups-note = Las últimas { $n } semanas, S{ $n } es esta. Empuje: pecho, deltoides anterior y lateral, tríceps. Tirón: espalda, deltoides posterior, trapecio, bíceps, antebrazos. Piernas: muslos, glúteos, cadera, pantorrillas.
map-groups-summary = Esta semana: empuje { $push }, tirón { $pull }, piernas { $legs } series
map-groups-empty = Nada registrado en las últimas ocho semanas.
link-invitation-name = Cómo te verá { $name }
link-invitation-name-help = Tu nombre o un apodo; puedes dejarlo vacío.
live-keep-going = Seguir entrenando
live-finish-left = Te faltan { $left } de { $total } ejercicios: { $names }.
live-finish-more = { $names } y { $count } más
live-target-range = Haz { $sets } { $sets ->
    [one] serie
   *[other] series
} de { $min } a { $max } repeticiones.
live-target-fixed = Haz { $sets } { $sets ->
    [one] serie
   *[other] series
} de { $reps } repeticiones.
live-target-sets = Haz { $sets } { $sets ->
    [one] serie
   *[other] series
}.
live-target-lighter = Hoy son menos (normalmente { $sets }).
live-target-effort = { $count ->
    [one] Para cuando sientas que te saldría 1 más.
   *[other] Para cuando sientas que te saldrían { $count } más.
}
live-target-limit = Llega hasta donde puedas con buena técnica.
live-target-rest = Descansa { $rest } entre series.
live-more-options = Más opciones
live-one-side = Un lado a la vez
live-one-side-detail = Para ejercicios de una mano o una pierna: anotas la izquierda y después la derecha.
live-superset-detail = Superserie: haces una serie de este y enseguida una del otro, y recién ahí descansas.
live-another-set = Otra serie
rest-less = Quitar 15 segundos
rest-more = Agregar 15 segundos
load-hint-bar = Anota el total: la barra más todos los discos.
load-hint-hand = Anota lo que pesa una sola mancuerna, aunque uses dos.
load-hint-machine = Anota el número que marca la máquina. Si lleva discos, suma los discos.
load-hint-body = Déjalo en 0 si usas solo tu cuerpo.
load-hint-other = Anota el peso que mueves en cada repetición.
load-plates-open = Calcular con los discos
load-plates-close = Ocultar la cuenta
load-plates-bar = ¿Cuánto pesa la barra?
load-plates-side = Discos en cada lado
load-plates-total = { $bar } + { $side } + { $side } = { $total }
effort-question = ¿Cuántas más te habrían salido?
effort-question-rpe = ¿Qué tan exigente fue?
effort-how = Piensa en cuántas repeticiones más podías hacer con buena técnica. Es opcional y ayuda a elegir tu próximo peso.
effort-none-left = No te salía ni una más: fue tu límite.
effort-some-left = { $count ->
    [one] Te habría salido 1 más: muy exigente.
   *[other] Te habrían salido { $count } más: buen esfuerzo.
}
effort-many-left = Te sobraban 4 o más: la próxima puedes subir el peso.
summary-headline-partial = Hiciste { $done } de { $total } ejercicios
summary-helped = También ayudaron, sin ser el foco: { $muscles }.
summary-item-partial = { $done } de { $planned } series
summary-item-left = No lo hiciste hoy
summary-routine-sets = { $done } de { $planned } series
summary-routine-left = Solo cuenta lo que hiciste. Lo que faltó no suma a tu mapa ni a tu semana.
starter-update-overline = NUEVA VERSIÓN DE TU RUTINA
starter-update-title = Más corta y fácil de empezar
starter-update-title-more = Tu rutina, un paso más
starter-update-body = Ajustada a cómo vienes entrenando. Tus sesiones guardadas no cambian.
starter-update-action = Usar esta versión
starter-update-done = Rutina actualizada
starter-first-weeks = Las primeras semanas son cortas a propósito: dos series por ejercicio y máquinas fáciles de aprender. Después de unas seis sesiones te proponemos sumar un poco.
day-load-title = Sesión más corta hoy
day-load-offer-title = ¿Prefieres una sesión más corta hoy?
day-load-check-in = Por lo que contaste en tu registro de hoy, bajamos las series al { $share }.
day-load-cycle = Por lo que registraste, bajamos las series al { $share }.
day-load-offer-body = Si hoy tu cuerpo pide menos, hacemos el { $share } de las series. Si te sientes bien, entrena normal.
day-load-whole = Hacer la completa
day-load-lighter = Hacer la corta
