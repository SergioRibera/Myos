## Alimentación (N1–N5, DB4, tarjeta de dieta de M8, E5)

nav-diet = Alimentación
diet-title = Alimentación
diet-today = Hoy
diet-pick-day = Elegir día
diet-previous-day = Día anterior
diet-next-day = Día siguiente
diet-energy = Energía
diet-protein = Proteína
diet-carbs = Carbos
diet-fat = Grasas
diet-of-target = de { $target }
diet-of-grams = { $value } / { $target }
diet-estimate = ≈ { $value }
diet-meal = Comida
diet-slot-breakfast = Desayuno
diet-slot-lunch = Almuerzo
diet-slot-dinner = Cena
diet-slot-snack = Merienda
diet-slot-pre = Pre-entreno
diet-slot-post = Post-entreno
diet-size-small = Liviano
diet-size-medium = Normal
diet-size-large = Abundante
diet-protein-low = Poca
diet-protein-medium = Media
diet-protein-high = Mucha
diet-day-training = Día de entreno
diet-day-rest = Día de descanso
diet-day-any = Todos los días
diet-plan-own = Tu plan
diet-plan-professional = Plan de { $name } · nutricionista
diet-plan-professional-unnamed = Plan de tu nutricionista
diet-meal-numbers = { $energy } · { $protein } prot.
diet-quick-unknown = Registro rápido · todavía sin estimación
diet-energy-unknown = Energía desconocida
diet-quick-detail = Plato { $size }, proteína { $protein }
diet-from-plan = { $foods } · del plan
diet-swapped = { $foods } · intercambio permitido
diet-changed = { $foods } · cambiaste el plan
diet-ate-it = Lo comí
diet-log-another = Registrar otra comida
diet-log-meal = Registrar comida
diet-approximate = Las calorías son aproximadas · ajusta porciones en cada comida.
diet-hidden = { $count ->
    [one] { $count } comida se registró con una versión más nueva de Myos y no se muestra.
   *[other] { $count } comidas se registraron con una versión más nueva de Myos y no se muestran.
}
diet-no-plan-banner = Sin plan nutricional: las comidas se cuentan sin objetivos.
diet-no-plan-action = Ver plan
diet-no-plan-title = Sin plan nutricional
diet-no-plan-body = Escribe tus propios objetivos y comidas, o recibe el plan que te envíe tu nutricionista.
diet-empty-title = Sin comidas registradas
diet-empty-body = Elige cómo quieres registrar. Puedes cambiarlo cuando quieras.
diet-mode-quick = Rápido
diet-mode-quick-detail = kcal y proteína aprox. · 10 s
diet-mode-detailed = Detallado
diet-mode-photo = Foto · pronto
diet-mode-detailed-detail = alimentos, porciones y macros
diet-projection-row = Hacia dónde va tu peso
diet-done = Listo
diet-when = { $slot } · { $time }
diet-when-title = ¿Cuándo comiste?
diet-which-meal = Qué comida
diet-log-slot = Registrar { $meal }
diet-save-slot = Guardar { $meal }
diet-meal-gone-title = No hay una comida abierta
diet-meal-gone-body = Vuelve y empieza una nueva desde el día.
diet-delete = Eliminar comida
diet-delete-title = ¿Eliminar esta comida?
diet-delete-body = Sale del día y de los totales. No se puede deshacer.

## Registro rápido (N3)

diet-quick-title = ¿Cuánto comiste?
diet-quick-protein = Proteína
diet-quick-tip = Tip: “Mucha” ≈ una palma de carne, pescado o huevos (30 g).
diet-quick-basis-history = { $meals ->
    [one] según { $meals } de tus comidas anteriores a esta hora
   *[other] según { $meals } de tus comidas anteriores a esta hora
}
diet-quick-basis-plan = según la comida que tu plan tiene a esta hora
diet-quick-basis-none = Todavía sin estimación: registra 3 comidas detalladas a esta hora y aparece acá.
diet-quick-needs-protein = Elige cuánta proteína tenía.
diet-frequent = Frecuentes
diet-frequent-line = { $name } · { $energy }

## Registro detallado (N2)

diet-search = Buscar alimentos
diet-search-hint = Busca en el catálogo, escanea un código de barras o elige algo que comiste hace poco.
diet-search-none-title = No encontramos nada
diet-search-none-body = Revisa cómo lo escribiste, o crea el alimento con su etiqueta.
diet-in-meal = En esta comida
diet-recent = Recientes
diet-food-detail = { $amount } · { $energy }
diet-food-brand = { $detail } · { $brand }
diet-food-saved = { $detail } · comida guardada
diet-portions = { $count } u.
diet-unit-grams = Gramos
diet-amount = Cantidad
diet-amount-portion = { $portion } · { $grams }
diet-amount-save = Guardar cambios
diet-remove-food = Quitar alimento
diet-needs-food = Agrega al menos un alimento.
diet-this-meal = Esta comida
diet-meal-total-line = { $energy } · { $protein } proteína
diet-plan-kcal = Plan: { $energy }
diet-save-frequent = Guardar como comida frecuente
diet-saved-frequent = Guardada: aparece en Frecuentes.
diet-off-attribution = Datos de productos: Open Food Facts ({ $license }), datos abiertos de personas de todo el mundo.

## Código de barras

diet-scan = Escanear código
diet-scan-prompt = Apunta al código de barras del producto
diet-barcode-type = Escribir un código
diet-barcode-title = Escanear un producto
diet-barcode-type-title = Escribir un código de barras
diet-barcode-subtitle = Los productos de tu región vienen de Open Food Facts; tus alimentos aparecen primero.
diet-barcode-field = Código de barras
diet-barcode-hint = 8 a 14 dígitos debajo de las barras
diet-barcode-invalid = Un código de barras tiene de 8 a 14 dígitos.
diet-barcode-look-up = Buscar
diet-barcode-found = Encontrado
diet-barcode-own = Uno de tus alimentos
diet-barcode-add = Agregar a la comida
diet-barcode-choose = Elegir cantidad
diet-per-100 = { $energy } cada 100 g
diet-barcode-not-found = No conocemos este producto
diet-barcode-not-found-body = No está en los productos de tu región. Créalo con la etiqueta y la próxima vez aparece.
diet-barcode-no-products = Todavía no hay productos para tu región
diet-barcode-no-products-body = Todavía no hay una descarga de Open Food Facts para tu región. Crea el alimento con su etiqueta; tus alimentos siempre aparecen.
diet-scan-denied = Myos no puede usar la cámara. Permítelo en los ajustes del sistema, o escribe el número.
diet-scan-unavailable = Este dispositivo no tiene escáner de códigos. Escribe el número.
diet-scan-unavailable-device = Este dispositivo no tiene escáner con cámara: escribe el número debajo de las barras.
diet-scan-failed = El escáner no funcionó. Inténtalo de nuevo o escribe el número.

## Crear un alimento

diet-create-food = Crear alimento
diet-create-food-subtitle = Copia la etiqueta: valores cada 100 g.
diet-create-food-save = Guardar alimento
diet-food-name = Nombre
diet-food-name-missing = Ponle un nombre al alimento.
diet-food-name-hint = p. ej. Barra de cereal
diet-food-energy-hint = como en la etiqueta, p. ej. 410
diet-food-brand-field = Marca (opcional)
diet-food-energy-field = Energía cada 100 g ({ $unit })
diet-food-energy-missing = Escribe la energía cada 100 g.
diet-food-per-100 = { $nutrient } cada 100 g (g, opcional)
diet-food-portion-field = Porción casera (opcional, p. ej. 1 barra)
diet-food-portion-grams = Gramos de esa porción

## Plan nutricional (N4)

diet-plan-title = Plan nutricional
diet-plan-edit = Editar plan
diet-plan-create = Crear mi plan
diet-plan-today = Hoy · { $kind }
diet-plan-meal-time = { $name } · { $time }
diet-plan-meal-empty = Sin alimentos
diet-plan-food = { $name } { $amount }
diet-plan-no-meals = Este tipo de día no tiene comidas.
diet-thousands = { $value }k
diet-free = libre
diet-no-targets = Sin objetivos
diet-target-protein = { $amount } proteína
diet-target-carbs = { $amount } carbos
diet-target-fat = { $amount } grasas
diet-plan-swaps-professional = Puedes cambiar una comida por otra equivalente. { $name } ve el cambio, no hace falta pedir permiso.
diet-plan-swaps-professional-unnamed = Puedes cambiar una comida por otra equivalente. Tu nutricionista ve el cambio, no hace falta pedir permiso.
diet-plan-swap-group = { $name }: { $foods }
diet-plan-guidance-title = Guía para { $goal }
diet-plan-guidance-protein = Para tu último pesaje: de { $min } a { $high } g de proteína por día.
diet-plan-from-professional-note = Solo tu nutricionista cambia este plan. Tus comidas se comparan con él.
diet-plan-empty-body = Un plan fija objetivos para días de entreno y de descanso y las comidas que buscas. Los días se comparan con él.
diet-plan-empty-note = Cuando tu nutricionista te envíe un plan, aparece acá.
diet-plan-own-name = Mi plan
diet-plan-name = Nombre del plan
diet-plan-name-missing = Ponle un nombre al plan.
diet-plan-every-day = Igual todos los días
diet-plan-split = Entreno y descanso
diet-plan-targets = Objetivos del día
diet-plan-target-energy = Energía (kcal)
diet-plan-target-protein = Proteína (g)
diet-plan-target-carbs = Carbos (g)
diet-plan-target-fat = Grasas (g)
diet-plan-target-invalid = Un número entero, o déjalo vacío.
diet-plan-meals = Comidas
diet-plan-add-meal = Agregar comida
diet-plan-add-food = Agregar alimento
diet-plan-search-hint = Escribe el nombre de un alimento.
diet-plan-search-none = Revisa cómo lo escribiste.
diet-plan-remove-meal = Quitar comida
diet-plan-time = Hora
diet-plan-no-time = Sin hora
diet-plan-delete = Eliminar plan
diet-plan-delete-title = ¿Eliminar tu plan?
diet-plan-delete-body = Los días que registraste quedan; dejan de compararse con este plan.

## Escritorio (DB4)

diet-desk-no-plan = Sin plan nutricional
diet-desk-week = Plan de la semana
diet-desk-week-empty = Sin un plan no hay objetivos por día.
diet-desk-projection-empty = Pésate algunas veces durante dos semanas para ver hacia dónde va tu peso.
estimate-tag = ≈ estimado

## Proyección (N5)

projection-title = Proyección
projection-if = Si sigues así
projection-band = { $low } – { $high } { $unit }
projection-by = hacia el { $day }
projection-today = hoy
projection-basis = Basado en { $balance } por día de promedio (últimas 6 semanas). La banda crece porque es menos seguro a futuro.
projection-goal = Objetivo
projection-goal-none = Sin peso objetivo
projection-goal-target = { $weight } { $unit }
projection-goal-by = { $target } para el { $day }
projection-goal-set = Definir peso objetivo
projection-goal-change = Cambiar objetivo
projection-goal-reached = Ya estás en tu objetivo.
projection-goal-stalled = Todavía no hay una tendencia clara hacia tu objetivo.
projection-goal-wrong-direction = Tu peso va en dirección contraria a tu objetivo.
projection-goal-out-of-reach = A este ritmo tu peso se estabiliza antes del objetivo.
projection-goal-eta = Llegarías hacia el { $day } (entre el { $earliest } y el { $latest }).
projection-goal-eta-open = Llegarías hacia el { $day } (desde el { $earliest }).
projection-goal-late = { $when } Es después del día que elegiste.
projection-seen = Lo que vemos en tus datos
projection-intake = Comes ≈ { $intake } por día ({ $days ->
    [one] { $days } día registrado completo
   *[other] { $days } días registrados completos
})
projection-expenditure = Así gastarías ≈ { $expenditure } por día. Es una estimación: una merienda sin registrar la mueve.
projection-intake-none = Faltan días detallados
projection-intake-none-body = Registra todas las comidas de 7 días en detalle para ver lo que comes y gastas.
projection-pace = Cambias { $rate } { $unit } por semana
projection-pace-fast = Más rápido que los { $limit } { $unit } por semana que recomienda { $goal }: bajar muy rápido cuesta músculo.
projection-pace-ok = Dentro del ritmo que recomienda { $goal }.
projection-confidence = Confianza: { $level }
projection-confidence-low = baja
projection-confidence-moderate = moderada
projection-confidence-high = alta
projection-confidence-body = { $points ->
    [one] { $points } día con pesaje
   *[other] { $points } días con pesaje
} en { $days ->
    [one] { $days } día.
   *[other] { $days } días.
}
projection-not-enough = Todavía faltan pesajes
projection-not-enough-body = { $count ->
    [one] Pésate { $count } vez más
   *[other] Pésate { $count } veces más
} { $days ->
    [0] para ver hacia dónde va tu peso.
    [one] durante al menos { $days } día más para ver hacia dónde va tu peso.
   *[other] durante al menos { $days } días más para ver hacia dónde va tu peso.
}
projection-stale = Tu último pesaje es viejo
projection-stale-body = El último fue el { $day }. Pésate de nuevo para proyectar desde hoy.
projection-no-data = Todavía no hay pesajes
projection-no-data-body = Pésate algunas veces por semana para ver tu tendencia y hacia dónde lleva.
projection-disclaimer = Proyecciones y sugerencias son estimaciones. No reemplazan a tu nutricionista.
projection-goal-title = Peso objetivo
projection-goal-subtitle = La proyección te dice cuándo llegarías.
projection-goal-date = Para una fecha
projection-goal-no-date = Sin fecha
projection-goal-remove = Quitar objetivo

## Yo (M8, E5) y medidas del cuerpo

me-body-fat = % grasa
me-waist = Cintura
me-goal = Objetivo
me-weight-change = { $change } en { $days } días
me-weight-trend-chart = Tendencia del peso
me-diet-today = Dieta de hoy
me-diet-of = / { $target }
me-diet-empty-body = Elige cómo quieres registrar. Puedes cambiarlo cuando quieras.
measure-hips = Cadera
measure-chest = Pecho
measure-neck = Cuello
measure-arm = Brazo
measure-forearm = Antebrazo
measure-thigh = Muslo
measure-calf = Pantorrilla
measure-skinfold = Pliegue cutáneo
weigh-in-measurements = Medidas (opcional)
register-food = Comida
register-body = Peso y medidas
unit-grams = { $grams } g
routine-link-scan = Escanear QR
routine-link-scan-prompt = Apunta al código QR de la rutina
routine-link-subtitle-scan = Escanea el código QR o pega el enlace que te enviaron.
routine-link-scan-denied = Myos no puede usar la cámara. Permítelo en los ajustes del sistema, o pega el enlace.
routine-link-scan-unavailable = Este dispositivo no tiene escáner de QR. Pega el enlace.
routine-link-scan-failed = Ese código no es un enlace de Myos, o el escáner falló. Inténtalo de nuevo o pega el enlace.
diet-discard-title = ¿Descartar esta comida?
diet-discard-body = Los alimentos y cantidades que agregaste todavía no se guardaron. Descártalos o sigue registrando.
diet-discard = Descartar
diet-keep-logging = Seguir registrando
diet-plan-week = Semana
diet-plan-by-weekday = Por día de la semana
diet-plan-by-weekday-split = Cada día de la semana es de entreno, de descanso o libre; apagado, el día sigue a si entrenaste.
diet-plan-by-weekday-every-day = Cada día de la semana sigue el plan o es libre.
diet-free-day = Día libre
diet-plan-weekday = { $weekday } · { $kind }
diet-plan-today-weekday = Hoy, { $weekday } · { $kind }
diet-plan-free-body = El plan no pide nada este día.
diet-plan-day-planned = Con plan
