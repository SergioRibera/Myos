app-name = Myos

## Errores (myos_app::ErrorId)

error-offline = No tienes conexión. Vuelve a intentarlo cuando estés en línea.
error-server-unavailable = El servidor no responde en este momento. Inténtalo de nuevo en un rato.
error-rate-limited = Demasiados intentos. Espera un momento y vuelve a intentarlo.
error-sign-in-required = Tu sesión terminó. Inicia sesión de nuevo para seguir sincronizando.
error-sign-in-cancelled = Se canceló el inicio de sesión.
error-sign-in-failed = No se pudo iniciar sesión. Inténtalo de nuevo o usa otro método.
error-provider-unavailable = El servicio de inicio de sesión no está disponible ahora.
error-invalid-code = Ese código es incorrecto o ya caducó.
error-invalid-link = Ese enlace no es válido.
error-account-deleted = Esta cuenta se eliminó. Sus datos se borraron de este dispositivo.
error-deletion-pending = Tu cuenta está programada para eliminarse, así que los cambios están en pausa.
error-forbidden = No puedes hacer eso.
error-not-found = Ya no existe.
error-conflict = Algo cambió mientras tanto. Recarga e inténtalo de nuevo.
error-seat-limit = La organización no tiene un puesto libre para otro profesional.
error-client-limit = La organización no tiene lugar para otro cliente.
error-link-inactive = El vínculo con este profesional terminó.
error-no-grant = Esos datos no están compartidos contigo.
error-share-unavailable = Este enlace caducó o fue revocado.
error-share-exhausted = Este enlace ya se usó todas las veces permitidas.
error-identity-in-use = Ese método de inicio de sesión pertenece a otra cuenta.
error-last-identity = No puedes quitar tu única forma de iniciar sesión.
error-invalid-input = Algún valor no es válido. Revísalo y vuelve a intentarlo.
error-update-required = Actualiza Myos para seguir sincronizando.
error-database-unavailable = No se pueden abrir tus datos en este dispositivo.
database-locked-body = Ahora no se puede leer la clave que protege tus datos. Desbloquea el dispositivo o el llavero y vuelve a intentarlo. No se borró nada.
database-locked-still = Sigue bloqueado. Desbloquea el dispositivo o el llavero y vuelve a intentarlo en un momento. No se borró nada.
error-account-mismatch = Este dispositivo tiene datos de otra cuenta.
error-unsynced-changes = Cambios que aún no están en el servidor: { $pending } por enviar, { $failed } rechazados. Si borras ahora, se pierden.
error-reauth-required = Por seguridad, primero confirma que eres tú.
error-not-this-account = Esa forma de iniciar sesión es de otra cuenta.
error-already-imported = Ese archivo ya se importó.
error-import-unreadable = Ese archivo no se puede leer como una exportación CSV.
error-import-unknown-format = Ese archivo no tiene columna de fecha ni de ejercicio: expórtalo desde Strong o Hevy, o nombra las columnas de tu planilla.
error-import-too-large = Ese archivo es demasiado grande para importarlo.
error-storage-failed = No se pudo guardar. Revisa el espacio libre y vuelve a intentarlo.
error-permission-denied = Se denegó el permiso. Puedes permitirlo en los ajustes del sistema.
error-platform-unavailable = Eso no está disponible en este dispositivo.
error-unexpected = Algo salió mal. Inténtalo de nuevo.

## Pantallas vacías (myos_app::Empty)

empty-nothing-yet = Todavía no hay nada aquí.
empty-nothing-in-period = No hay nada en este periodo.
empty-no-catalog = El catálogo de ejercicios todavía se está instalando.
empty-no-goal = Fija un objetivo para comparar tu entrenamiento con sus rangos.
empty-not-enabled = Esto está desactivado para tu perfil.
empty-signed-out = Inicia sesión para usar esto.
empty-no-clients = Todavía no tienes clientes.
empty-not-shared = Tu cliente no compartió esto.

## Avisos de inicio

home-notice-no-catalog = Los músculos aparecen cuando el catálogo de ejercicios esté instalado.
home-notice-no-goal = Fija un objetivo para ver cómo va tu entrenamiento.
home-notice-nothing-recent = Registra una sesión para empezar.

## Sincronización

sync-not-signed-in = Sin sincronizar: no hay una cuenta en este dispositivo.
sync-idle = Todo al día.
sync-syncing = Sincronizando…
sync-offline = Sin conexión. Los cambios se sincronizan cuando vuelvas a estar en línea.
sync-failing = Falló la sincronización. Se reintentará pronto.
sync-update-required = Actualiza Myos para seguir sincronizando.
sync-sign-in-required = Inicia sesión de nuevo para seguir sincronizando.

## Cuenta e inicio de sesión

auth-signed-out = No has iniciado sesión.
auth-code-sent = Te enviamos un código. Escríbelo para continuar.
auth-signed-in = Sesión iniciada.
auth-account-mismatch = Este dispositivo tiene datos de otra cuenta.
auth-sign-in-required = Tu sesión terminó. Inicia sesión de nuevo.
auth-account-deleted = Esta cuenta se eliminó.
sign-in-step-starting = Iniciando sesión…
sign-in-step-waiting = Termina de iniciar sesión en la ventana que se abrió.
sign-in-step-verifying = Comprobando tu inicio de sesión…
sign-in-method-google = Continuar con Google
sign-in-method-apple = Continuar con Apple
sign-in-method-google-browser = Continuar con Google
sign-in-method-apple-browser = Continuar con Apple

## Ciclo

cycle-day-usual = Día habitual
cycle-day-period = Menstruación
cycle-day-period-expected = Menstruación prevista
cycle-no-forecast-not-tracking = El seguimiento del ciclo está desactivado.
cycle-no-forecast-not-enough-data = Registra una menstruación o la duración habitual de tu ciclo para ver una previsión.
cycle-no-forecast-hormonal-contraception = Con anticoncepción hormonal el sangrado no sigue un ciclo natural, así que no hay previsión.
cycle-no-forecast-life-stage = No hay previsión durante el embarazo, después del parto ni durante la lactancia.
cycle-no-forecast-no-cycles = No hay previsión sin menstruaciones.
cycle-fertile-window = Ventana fértil estimada
cycle-ovulation-estimate = Ovulación estimada
cycle-fertile-estimate-notice = Es una estimación a partir de la duración de tus ciclos anteriores. No es un método anticonceptivo ni confirma la ovulación.
cycle-no-fertile-rules-version = No hay estimación de la ventana fértil.
cycle-no-fertile-not-tracking = El seguimiento del ciclo está desactivado.
cycle-no-fertile-not-enough-data = Registra tus menstruaciones para ver una estimación.
cycle-no-fertile-hormonal-contraception = La anticoncepción hormonal suele impedir la ovulación, así que no hay estimación.
cycle-no-fertile-pregnancy-or-postpartum = No hay estimación durante el embarazo, después del parto ni durante la lactancia.
cycle-no-fertile-no-cycles = No hay estimación sin menstruaciones.
cycle-no-fertile-irregular-cycles = Tus ciclos varían demasiado para estimarla con el calendario.
cycle-no-fertile-too-few-cycles = Registra al menos tres ciclos para ver una estimación.

## Datos de salud

health-available = Listo para importar.
health-not-installed = Instala Health Connect para importar tus datos de salud.
health-update-required = Actualiza Health Connect para importar tus datos de salud.
health-unsupported = Los datos de salud no están disponibles en este dispositivo.
health-restricted = Los datos de salud están bloqueados en este dispositivo.

## Notificaciones

notifications-granted = Las notificaciones están activadas.
notifications-not-determined = Permite las notificaciones para recibir recordatorios.
notifications-denied = Las notificaciones están desactivadas. Puedes activarlas en los ajustes del sistema.
notifications-unsupported = Este dispositivo no puede mostrar notificaciones.
notify-suggestions-title = Tu semana en Myos
notify-suggestions-body = Mira qué le puede faltar a tu entrenamiento esta semana.
notify-summary-title = Tu resumen semanal
notify-summary-body = Mira cómo te fue en la semana.
reminder-channel-name = Recordatorios
reminder-channel-description = Los recordatorios que configuras en Myos.
push-channel-professionals = De tus profesionales
push-channel-professionals-description = Rutinas, planes, comentarios, reportes y solicitudes que te envían tus profesionales.
push-channel-client-alerts = Alertas de clientes
push-channel-client-alerts-description = Alertas nuevas en las fichas de tus clientes.
push-channel-account = Tu cuenta
push-channel-account-description = Avisos sobre tu cuenta, como un borrado que pediste.
reminder-workout-title = Hora de entrenar
reminder-workout-body = Tu sesión te espera.
reminder-check-in-title = ¿Cómo amaneciste hoy?
reminder-check-in-body = Cuéntanos cómo dormiste y cómo te sientes, antes de entrenar.
reminder-feeling-title = ¿Cómo te sentiste en la sesión?
reminder-feeling-body = Toca para contarlo en el resumen de tu entrenamiento.
reminder-meals-title = Registra tus comidas
reminder-meals-body = Mantén al día tu registro de comidas.
reminder-weigh-in-title = Pesaje
reminder-weigh-in-body = Es hora de registrar tu peso.
reminder-period-soon-title = Myos
reminder-period-soon-body = Tienes un recordatorio.
launch-preparing = Preparando tus datos
launch-failed-title = Myos no pudo iniciar
launch-failed-body = Cierra la app y vuelve a abrirla. No se borró nada.
