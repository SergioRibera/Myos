import-title = Importar historial
import-start-title = Trae tus entrenamientos de otra app
import-start-body = Una exportación CSV de Strong, Hevy o una planilla con columnas de fecha y ejercicio. Revisamos cada ejercicio antes de guardar.
import-start-steps = Strong: Ajustes · Exportar datos. Hevy: Ajustes · Exportar e importar datos · Exportar entrenamientos. Una planilla: guárdala como CSV.
import-pick = Elegir archivo
import-private = El archivo se lee en este dispositivo; no se envía a ningún lado.
import-no-picker = Este dispositivo no tiene selector de archivos.
import-open-failed = No se pudo abrir el archivo.
import-source-strong = Strong
import-source-hevy = Hevy
import-source-generic = Planilla
import-from = Desde { $source }
import-summary = { $workouts ->
    [one] 1 entrenamiento
   *[other] { $workouts } entrenamientos
} · { $sets ->
    [one] 1 serie
   *[other] { $sets } series
}
import-days = Del { $first } al { $last } de { $year }
import-skipped = { $count ->
    [one] 1 fila no se puede leer y queda fuera
   *[other] { $count } filas no se pueden leer y quedan fuera
}
import-skip-line = Línea { $line }: { $why }
import-skipped-more = y { $count } más
import-skip-date = sin una fecha que se pueda leer
import-skip-exercise = sin nombre de ejercicio
import-skip-value = un número que no es un número
import-skip-empty = sin nada registrado
import-skip-not-a-set = un descanso, no una serie
import-exercises = Ejercicios · { $matched } de { $total } asignados
import-matched = Como { $exercise }
import-unmatched = Sin asignar: sus series quedan fuera
import-sets = { $count ->
    [one] 1 serie
   *[other] { $count } series
}
import-confirm = { $count ->
    [one] Importar 1 entrenamiento
   *[other] Importar { $count } entrenamientos
}
import-nothing = Asigna un ejercicio para importar
import-duplicates-note = Un entrenamiento que empieza a la misma hora que una sesión que ya tienes se omite, así nada se cuenta dos veces.
import-done = Importado
import-done-summary = { $sessions ->
    [one] 1 sesión
   *[other] { $sessions } sesiones
} · { $sets ->
    [one] 1 serie
   *[other] { $sets } series
}
import-done-duplicates = { $count ->
    [one] 1 entrenamiento ya estaba y se omitió.
   *[other] { $count } entrenamientos ya estaban y se omitieron.
}
import-done-unmatched = { $count ->
    [one] 1 serie sin ejercicio asignado quedó fuera.
   *[other] { $count } series sin ejercicio asignado quedaron fuera.
}
import-done-invalid = { $count ->
    [one] 1 serie con valores que una sesión no admite quedó fuera.
   *[other] { $count } series con valores que una sesión no admite quedaron fuera.
}
import-see-history = Ver historial
import-undo = Deshacer importación
import-undo-title = ¿Deshacer esta importación?
import-undo-body = { $count ->
    [one] Se borra la sesión importada. Puedes volver a importar el archivo después.
   *[other] Se borran las { $count } sesiones importadas. Puedes volver a importar el archivo después.
}
import-undone = Importación deshecha.
import-candidates = Ejercicios de Myos que pueden ser
import-no-candidates = Ningún ejercicio con un nombre parecido. Búscalo en la biblioteca o déjalo fuera.
import-search-library = Buscar en la biblioteca
import-leave-out = No importar este ejercicio
