# Probar Myos en un teléfono Android

Guía para instalar la versión de depuración en un teléfono real, qué
probar, cómo sacar los registros y cómo informar de un fallo. Al final,
cómo crear la clave de firma de las versiones publicadas.

## 1. El APK de depuración

- Arquitectura `arm64-v8a` (cualquier teléfono de los últimos años).
  Android 8.0 (API 26) o posterior.
- Depurable (`debuggable`) y firmado con la clave de depuración de la
  máquina que lo compiló (`~/.android/debug.keystore`). Un APK firmado con
  otra clave (otra máquina, la versión publicada) no puede instalarse
  encima: hay que desinstalar primero, y eso borra los datos locales.
- El código Rust está optimizado (perfil `device` de `Cargo.toml`) pero
  conserva las comprobaciones de depuración. El APK pesa bastante (lleva
  tablas de líneas para que los fallos indiquen archivo y línea).

Compilarlo (desde `android/`, con el SDK, el NDK 28.2 (o 26.3 si solo compilás arm64) y Rust con el
objetivo `aarch64-linux-android`; además `make` y `perl` para OpenSSL):

```sh
gradle :app:assembleDebug -Pistmo.abis=arm64-v8a -Pmyos.cargoProfile=device
# → app/build/outputs/apk/debug/app-arm64-v8a-debug.apk
```

Sin `-Pmyos.cargoProfile=device` el código Rust se compila sin optimizar
(perfil `dev`): sirve para iterar, no para juzgar la fluidez.

## 2. Instalar

### Con cable (recomendado)

1. En el teléfono: Ajustes > Acerca del teléfono > tocar 7 veces
   «Número de compilación». Después Ajustes > Sistema > Opciones de
   desarrollador > activar «Depuración USB».
2. Conectar por USB y aceptar la huella del ordenador en el teléfono.
3. En el ordenador (`nix shell nixpkgs#android-tools` da `adb`):

```sh
adb devices                       # debe listar el teléfono como "device"
adb install -r -t myos-debug-arm64-v8a.apk
adb shell am start -n rs.sergioribera.myos/dev.istmo.runtime.IstmoGameActivity
```

Para empezar desde cero (vuelve a mostrar el primer uso):
`adb uninstall rs.sergioribera.myos` y volver a instalar.

### Sin cable

Copiar el APK al teléfono (Drive, Telegram, correo, cable en modo
archivos), abrirlo desde la app Archivos y permitir «Instalar apps
desconocidas» para esa app cuando lo pida. Play Protect puede avisar de
una app no reconocida: «Instalar de todas formas».

## 3. Servidor: con o sin él

La app funciona **sin servidor**: todo se guarda en el teléfono, cifrado,
y se puede registrar una sesión entera, el peso, la dieta y el ciclo sin
conexión. El servidor sólo hace falta para iniciar sesión, sincronizar
entre dispositivos, compartir rutinas y el panel de profesionales.

- **APK por defecto**: apunta a `https://myos.sergioribera.rs`. Mientras
  ese servidor no esté desplegado, iniciar sesión y sincronizar fallan
  con un aviso; nada local se pierde.
- **Servidor local por USB**: compilar el APK con la dirección del
  servidor (se fija al compilar; un teléfono no tiene variables de
  entorno):

  ```sh
  MYOS_SERVER_URL=http://127.0.0.1:8080 \
    gradle :app:assembleDebug -Pistmo.abis=arm64-v8a -Pmyos.cargoProfile=device
  ```

  y redirigir el puerto del teléfono al ordenador (hay que repetirlo cada
  vez que se reconecta el cable):

  ```sh
  adb reverse tcp:8080 tcp:8080
  ```

  La app sólo acepta `http` hacia la propia máquina (`127.0.0.1`,
  `localhost`); cualquier otra dirección debe ser `https`. Por eso se usa
  `adb reverse` y no la IP del ordenador en la red Wi-Fi.

  El servidor local necesita PostgreSQL y un buzón para los códigos de
  inicio de sesión. Con la shell de desarrollo (`nix develop`):

  ```sh
  D=$HOME/.cache/myos-dev-server && mkdir -p $D
  initdb -D $D/data -U postgres --auth=trust -E UTF8
  pg_ctl -D $D/data -o "-k $D -c listen_addresses=''" -l $D/pg.log -w start
  for sql in "CREATE ROLE myos_owner LOGIN" "CREATE ROLE myos_runtime NOLOGIN" \
             "CREATE ROLE myos_app LOGIN IN ROLE myos_runtime" \
             "CREATE DATABASE myos OWNER myos_owner"; do
    psql -h $D -U postgres -d postgres -c "$sql"
  done
  # Buzón de prueba: los códigos se leen en http://127.0.0.1:8025
  nix shell nixpkgs#mailpit -c mailpit --smtp 127.0.0.1:1025 --listen 127.0.0.1:8025 &
  MYOS_MIGRATE_URL="host=$D user=myos_owner dbname=myos" \
  MYOS_DATABASE_URL="host=$D user=myos_app dbname=myos" \
  MYOS_AUTH_SECRET=$(head -c 32 /dev/urandom | base64 -w0) \
  MYOS_SMTP_URL=smtp://127.0.0.1:1025 MYOS_MAIL_FROM="Myos <no-reply@localhost>" \
  RUST_LOG=info cargo run -p myos-server
  ```

  Para los avisos con la app cerrada, el servidor necesita su clave VAPID
  (se genera una vez y se guarda):

  ```sh
  cargo run -p myos-server -- vapid-key | sed '/^public key:/d' > $D/vapid.pem
  MYOS_PUSH_VAPID_KEY_FILE=$D/vapid.pem MYOS_PUSH_CONTACT=mailto:yo@example.com …
  ```

  Guardar `MYOS_AUTH_SECRET` entre arranques: si cambia, las cuentas
  creadas por correo dejan de encontrarse. Iniciar sesión con Google o
  Apple necesita los identificadores de cliente (`docs/server.md`); con
  correo basta el buzón de prueba.

## 4. Qué probar

Anotar en cada punto si funciona, qué falla y en qué pantalla.

1. **Primer arranque sin red** (modo avión): la app abre, el primer uso
   se completa, no se queda en negro ni se cierra. Tiempo hasta ver la
   primera pantalla.
2. **Permisos**: notificaciones (Android 13+ lo pregunta), Health Connect
   (en Android 14+ viene con el sistema; en 9–13 es una app de la tienda:
   sin ella, la app debe decir que no está disponible y seguir), cámara
   para escanear códigos de barras o QR. Probar a negarlos: la app sigue
   funcionando.
3. **Teclado**: escribir en cada campo (nombre, peso, buscador de
   ejercicios, correo, código). El campo enfocado queda por encima del
   teclado; borrar, el botón de acción del teclado (siguiente / hecho),
   autocorrector y dictado.
4. **Atrás**: el gesto o botón atrás cierra hojas y diálogos, vuelve
   atrás en las pilas de pestañas y en la pantalla inicial sale de la app
   (una sola vez, no dos pantallas de golpe).
5. **Rotación y tamaño**: girar en cada pantalla principal, pantalla
   dividida, cambiar tamaño de letra y tema claro/oscuro desde Ajustes del
   sistema con la app abierta. Nada se reinicia ni se pierde.
6. **Sesión completa sin red**: empezar un entrenamiento, añadir
   ejercicios, series, peso, repeticiones, descanso (la notificación del
   descanso aparece con la app en segundo plano), terminarlo y ver el
   resumen y el mapa muscular actualizados.
7. **Segundo plano**: salir a otra app a mitad de la sesión, bloquear la
   pantalla, volver: la sesión sigue donde estaba. Volver de un diálogo
   del sistema (permiso, selector de archivos, compartir): la pantalla se
   actualiza sin tener que tocarla.
8. **Sincronizar** (con servidor): iniciar sesión por correo, registrar
   algo sin red, volver a conectar y comprobar que llega al servidor.
9. **Enlaces**: `adb shell am start -a android.intent.action.VIEW -d
   "myos://r/<token>" rs.sergioribera.myos` con la app cerrada y abierta.
10. **Avisos con la app cerrada** (con servidor y la clave VAPID): sin
    ninguna app de avisos, Ajustes → Notificaciones muestra «Recibe avisos
    con la app cerrada» con ntfy y Sunup; instalar ntfy (Google Play o
    F-Droid), volver a Myos: pasa a «Te avisamos aunque Myos esté
    cerrada». Con otra cuenta como profesional, enviar una rutina o pedir
    más datos con la app del cliente cerrada: llega el aviso, sin nombres
    ni datos en la pantalla bloqueada; tocarlo abre Profesionales. Con la
    app abierta, el aviso aparece dentro de la app con «Ver».
11. **Fluidez**: desplazarse por el mapa de inicio, el historial y la
    sesión en curso. Notar tirones.

## 5. Registros (logcat)

La app escribe con la etiqueta `myos`; cada línea empieza por el módulo
que la emite. Los fallos de Rust (`panic`) salen con
`panic on thread <hilo>` y la traza.

```sh
adb logcat -c                                   # vaciar antes de reproducir
# … reproducir el fallo …
adb logcat -d -v threadtime -s myos:V AndroidRuntime:E DEBUG:V libc:F > myos.log
adb logcat -d -b crash > crash.log              # cierres de la app
```

En vivo: `adb logcat -v color -s myos:V AndroidRuntime:E`.

Rendimiento:

```sh
adb shell am start -W -n rs.sergioribera.myos/dev.istmo.runtime.IstmoGameActivity  # TotalTime = arranque
adb shell dumpsys gfxinfo rs.sergioribera.myos  # fotogramas lentos
adb shell dumpsys meminfo rs.sergioribera.myos  # memoria
```

`TotalTime` mide hasta el primer fotograma, que es la pantalla de carga
(el logo y la línea de progreso): la base de datos, el catálogo y los
cálculos derivados se preparan detrás. Cuánto tardó eso lo dice el log:
`adb logcat -d -s myos | grep "ready after"`.

## 6. Informar de un fallo

Abrir un issue con:

- Qué hacías (pasos exactos), qué esperabas y qué pasó.
- Modelo del teléfono y versión de Android
  (`adb shell getprop ro.product.model`, `adb shell getprop
  ro.build.version.release`).
- Commit o fecha del APK.
- Captura (`adb exec-out screencap -p > captura.png`) o vídeo
  (`adb shell screenrecord /sdcard/fallo.mp4`, después `adb pull`).
- `myos.log` y `crash.log` del apartado anterior. Revisar que no lleven
  datos personales (correo, nombre) antes de adjuntarlos.

## 7. Firma de las versiones publicadas

El flujo `.github/workflows/release.yml` firma los APK y el `.aab` con la
clave guardada en cuatro secretos del repositorio. Sin ellos las versiones
salen sin firmar. **La clave es para siempre**: si se pierde, las
actualizaciones de la app ya instalada (y de Play Store) dejan de ser
posibles. Guardar el `.jks` y la contraseña en un gestor de contraseñas y
una copia fuera del ordenador.

Crear la clave (una vez; `keytool` viene con el JDK,
`nix shell nixpkgs#jdk`). Con almacenes PKCS12 la contraseña del almacén y
la de la clave deben ser la misma:

```sh
keytool -genkeypair -v \
  -keystore myos-release.jks -storetype PKCS12 \
  -alias myos -keyalg RSA -keysize 4096 -validity 10000 \
  -dname "CN=Myos"
```

Subirla a GitHub (`gh` autenticado en el repositorio):

```sh
base64 -w0 myos-release.jks | gh secret set ANDROID_KEYSTORE_B64
gh secret set ANDROID_STORE_PASSWORD     # pega la contraseña
gh secret set ANDROID_KEY_ALIAS --body myos
gh secret set ANDROID_KEY_PASSWORD       # la misma contraseña
```

Huella SHA-256 del certificado (para `MYOS_ANDROID_CERT_SHA256` del
servidor, que publica `/.well-known/assetlinks.json` para los App Links, y
para el `MYOS_ANDROID_CERT_SHA256` del build, que escribe el mismo archivo
en `.istmo/site-association/`):

```sh
keytool -list -v -keystore myos-release.jks -alias myos | grep SHA256
# o de un APK ya firmado:
apksigner verify --print-certs app-arm64-v8a-release.apk | grep SHA-256
```

Ese valor (`AB:CD:…`, los `:` son opcionales) va en el servidor como
`MYOS_ANDROID_CERT_SHA256`. Para que los enlaces `https` abran también las
versiones de depuración, añadir separada por comas la huella de la clave
de depuración:

```sh
keytool -list -v -keystore ~/.android/debug.keystore -alias androiddebugkey \
  -storepass android | grep SHA256
```

Si la app se publica en Play Store con «Firma de apps de Google Play»,
Google vuelve a firmar con su propia clave: añadir también la huella que
muestra Play Console (Configuración > Integridad de la app).
