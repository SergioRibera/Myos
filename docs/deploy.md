# Puesta en marcha del servidor (k3s en un VPS)

Guía paso a paso para poner `myos-server` en producción en un VPS de
Contabo con k3s (Traefik viene incluido). Todo lo de `deploy/k3s` está
preparado pero **no se ha aplicado en ningún sitio**: nada de esto se
ejecuta hasta que decidas lanzar. Los detalles de cada variable están en
[`server.md`](server.md) y la API en [`api.md`](api.md).

## Qué hay en el repositorio

| Ruta | Qué es |
|---|---|
| `nix/server.nix` | binario de release (`nix build .#myos-server`, nunca con `dev-auth`) e imagen OCI por capas (`nix build .#myos-server-image`), usuario `65534`, escucha en `0.0.0.0:8080`, logs JSON |
| `.github/workflows/server.yml` | tests del servidor contra PostgreSQL, build de la imagen, validación offline de los manifiestos; publica en GHCR **solo** con un tag `server-v*` y tras aprobar el entorno `ghcr` |
| `deploy/k3s/base` | Deployment (1 réplica, sondas, `preStop`, raíz de solo lectura, sin root), Service, Job de migración, NetworkPolicy, clúster CloudNativePG con roles y backups continuos (PITR) a S3, Ingress de Traefik con TLS y middlewares |
| `deploy/k3s/components/cert-manager` | `ClusterIssuer` de Let's Encrypt y la anotación del Ingress (quítalo si traes tu propio certificado) |
| `deploy/k3s/components/traefik-k3s` | `HelmChartConfig` del Traefik de k3s: IP real del cliente (`externalTrafficPolicy: Local`), sin confiar en `X-Forwarded-*` entrantes, timeouts de 180 s |
| `deploy/k3s/components/ntfy` | opcional: ntfy propio como distribuidor UnifiedPush |
| `deploy/k3s/overlays/example` | overlay de ejemplo: dominio, imagen, bucket; cópialo a `overlays/production` |

Por qué **una sola réplica**: los límites de peticiones y los cupos por
cuenta viven en la memoria de cada instancia; con N réplicas el límite
real sería N veces mayor. Todo lo demás (jobs, push, Strava, migraciones)
ya es seguro con varias.

## Lista de comprobación

### 1. Cuentas y servicios externos

- [ ] **VPS** con k3s instalado (`curl -sfL https://get.k3s.io | sh -`), al
  menos 2 vCPU / 4 GB. Abre solo 22, 80 y 443 en el firewall.
- [ ] **Dominio**: decide el host público (el ejemplo usa
  `myos.sergioribera.rs`; es configurable). Ese mismo host sirve la API,
  `/.well-known/*` y los enlaces `/i/`, `/r/`, `/o/`.
- [ ] **Bucket S3** para backups, fuera del VPS (Contabo Object Storage,
  Backblaze B2, Cloudflare R2…). Crea un bucket privado y una clave con
  permiso solo sobre él. Apunta endpoint, bucket, access key y secret.
- [ ] **Correo (SMTP)** para los códigos de acceso. Recomendado: Resend.
  1. Crea la cuenta y añade el dominio de envío (p. ej.
     `myos.sergioribera.rs` o un subdominio `mail.`).
  2. Publica los registros DNS que pide (SPF `TXT`, DKIM `TXT`/`CNAME` y
     el `MX` de rebote) y espera a que marque el dominio como verificado.
     Añade también un `TXT` DMARC: `_dmarc` → `v=DMARC1; p=quarantine`.
  3. Crea una API key solo de envío. La URL SMTP queda
     `smtps://resend:<API_KEY>@smtp.resend.com:465`.
  4. Remitente: `Myos <no-reply@tu-dominio>` (`MYOS_MAIL_FROM`).
  Cualquier otro proveedor con SMTP sobre TLS sirve igual.
- [ ] **GitHub**: en Settings → Environments crea `ghcr` con revisores
  obligatorios (tú). El workflow solo publica la imagen con un tag
  `server-v<versión>` y tras tu aprobación.

### 2. DNS

- [ ] Registro `A` del host público → IPv4 del VPS. Si usas ntfy propio,
  otro para `push.<dominio>`. **Sin `AAAA`**: k3s instala por defecto un
  clúster solo IPv4 y ServiceLB solo escucha en IPv4, así que un `AAAA`
  mandaría a los clientes con IPv6 (y a Let's Encrypt, que prefiere IPv6
  para validar) a una dirección donde nadie atiende el 443. Añádelo solo
  si montas el clúster dual-stack (`--cluster-cidr` y `--service-cidr` con
  un rango IPv6 cada uno) y compruebas `curl -6 https://<host>/health`.
- [ ] Espera a que resuelva (`dig +short myos.sergioribera.rs`) antes del
  paso 5: Let's Encrypt valida por HTTP.

### 3. Operadores en el clúster

Instala con versiones fijadas (mira la última estable de cada uno y
anótala):

- [ ] **cert-manager**:
  `kubectl apply -f https://github.com/cert-manager/cert-manager/releases/download/vX.Y.Z/cert-manager.yaml`
- [ ] **CloudNativePG**:
  `kubectl apply --server-side -f https://raw.githubusercontent.com/cloudnative-pg/cloudnative-pg/release-1.X/releases/cnpg-1.X.Y.yaml`
- [ ] **Barman Cloud Plugin** de CloudNativePG (backups a S3; necesita
  cert-manager):
  `kubectl apply -f https://github.com/cloudnative-pg/plugin-barman-cloud/releases/download/vA.B.C/manifest.yaml`

### 4. Secretos

Ningún secreto está en el repositorio. Crea el namespace y luego cada
secreto (las contraseñas, **solo letras y números**: se insertan en una
cadena de conexión):

```sh
kubectl create namespace myos
kubectl label namespace myos pod-security.kubernetes.io/enforce=restricted

# Roles de PostgreSQL (los usa CloudNativePG al crear el clúster).
kubectl -n myos create secret generic myos-db-owner --type=kubernetes.io/basic-auth \
  --from-literal=username=myos_owner \
  --from-literal=password="$(openssl rand -hex 24)"
kubectl -n myos create secret generic myos-db-app --type=kubernetes.io/basic-auth \
  --from-literal=username=myos_app \
  --from-literal=password="$(openssl rand -hex 24)"
kubectl -n myos label secret myos-db-app cnpg.io/reload=true

# Backups.
kubectl -n myos create secret generic myos-backup-s3 \
  --from-literal=ACCESS_KEY_ID='…' --from-literal=ACCESS_SECRET_KEY='…'

# Clave VAPID de push (una sola vez; guárdala también fuera del clúster).
nix run .#myos-server -- vapid-key > vapid.txt   # el PEM y luego "public key: …"
sed '/^public key:/d' vapid.txt > vapid.pem
kubectl -n myos create secret generic myos-server-keys --from-file=vapid.pem=vapid.pem
shred -u vapid.txt vapid.pem

# Entorno del servidor.
kubectl -n myos create secret generic myos-server \
  --from-literal=MYOS_AUTH_SECRET="$(openssl rand -base64 32)" \
  --from-literal=MYOS_SMTP_URL='smtps://resend:<API_KEY>@smtp.resend.com:465' \
  --from-literal=MYOS_ANDROID_CERT_SHA256='<huella SHA-256, ver abajo>' \
  --from-literal=MYOS_GOOGLE_CLIENT_IDS='938835147023-r11ahqk64rc9oajo63h220r5ddash7bk.apps.googleusercontent.com,938835147023-0r9tug26ekq7mckqntem8if0ouj3h67t.apps.googleusercontent.com' \
  --from-literal=MYOS_GOOGLE_WEB_CLIENT_ID='938835147023-0r9tug26ekq7mckqntem8if0ouj3h67t.apps.googleusercontent.com' \
  --from-literal=MYOS_GOOGLE_CLIENT_SECRET='<secreto del cliente de escritorio>' \
  --from-literal=MYOS_APPLE_TEAM_ID='' \
  --from-literal=MYOS_APPLE_CLIENT_IDS=''
```

Claves del secreto `myos-server` (las vacías se pueden omitir):

| Clave | Qué es |
|---|---|
| `MYOS_AUTH_SECRET` | 32 bytes aleatorios en base64. **No cambiarla nunca**: las identidades por correo dependen de ella |
| `MYOS_SMTP_URL` | URL SMTP del proveedor |
| `MYOS_ANDROID_CERT_SHA256` | huellas de los certificados de firma Android, separadas por comas |
| `MYOS_GOOGLE_CLIENT_IDS` | client ids de Google aceptados: el web (Android) y el de escritorio |
| `MYOS_GOOGLE_WEB_CLIENT_ID`, `MYOS_GOOGLE_CLIENT_SECRET` | cliente de escritorio y su secreto, para el inicio de sesión por navegador (los dos o ninguno) |
| `MYOS_APPLE_TEAM_ID`, `MYOS_APPLE_CLIENT_IDS` | Team ID y bundle/services ids de Apple (cuando haya cuenta de Apple) |

Copia de seguridad de los secretos: guarda `MYOS_AUTH_SECRET`, el PEM
VAPID y las contraseñas en tu gestor de contraseñas. Sin la primera y la
segunda, al reinstalar se pierden las identidades por correo y todos los
dispositivos tienen que volver a registrar push.

**Huella SHA-256 del certificado Android** (para App Links,
`/.well-known/assetlinks.json`):

- Con la keystore de release (la de los secretos `ANDROID_KEYSTORE_B64`…):
  `keytool -list -v -keystore release.jks -alias <alias>` → línea `SHA256:`.
- O del APK firmado: `apksigner verify --print-certs app-release.apk`.
- Si publicas en Google Play con Play App Signing, añade **también** la
  huella de la clave de firma de la app que muestra Play Console (Setup →
  App signing). Ambas van separadas por comas.

**assetlinks / AASA**: los sirve el propio servidor en
`https://<host>/.well-known/assetlinks.json` (con
`MYOS_ANDROID_CERT_SHA256`) y `/.well-known/apple-app-site-association`
(con `MYOS_APPLE_TEAM_ID`), para el paquete/bundle de `MYOS_APP_ID`
(`rs.sergioribera.myos` por defecto). No hace falta subir nada más.

### 5. Overlay de producción

- [ ] `cp -r deploy/k3s/overlays/example deploy/k3s/overlays/production`
- [ ] En `kustomization.yaml`: dominio (Ingress, `MYOS_PUBLIC_URL`),
  `MYOS_MAIL_FROM`, `MYOS_PUSH_CONTACT`, email de Let's Encrypt, bucket y
  endpoint S3 (`ObjectStore`), y el `digest` de la imagen.
- [ ] `MYOS_TRUSTED_PROXIES` = el rango de pods del nodo donde corre
  Traefik (`kubectl get node -o jsonpath='{.items[*].spec.podCIDR}'`,
  normalmente `10.42.0.0/24` en un solo nodo). Solo Traefik puede abrir
  conexiones al puerto del servidor (NetworkPolicy `myos-server`; las
  sondas del kubelet las permite k3s sin regla), así que ningún otro pod
  puede saltarse Traefik ni falsear `X-Forwarded-For`.
- [ ] Fija versiones: `imageName` de PostgreSQL (p. ej. `…/postgresql:17.6`)
  y la imagen de ntfy si lo usas.
- [ ] Comprueba sin clúster:
  `nix shell nixpkgs#kustomize nixpkgs#kubeconform -c sh -c 'kustomize build deploy/k3s/overlays/production | kubeconform -strict -summary -ignore-missing-schemas -'`

### 6. Publicar la imagen

- [ ] Sube la versión en `crates/server/Cargo.toml` si cambió.
- [ ] `git tag server-v0.1.0 && git push origin server-v0.1.0`.
- [ ] Aprueba el entorno `ghcr` en la ejecución del workflow. El job
  imprime el digest (`ghcr.io/sergioribera/myos-server@sha256:…`): ponlo en
  el overlay. Haz el paquete de GHCR privado o público según prefieras (si
  es privado, añade un `imagePullSecret`).

### 7. Primer despliegue (orden)

1. `kubectl apply -k deploy/k3s/overlays/production` crea todo. La primera
   vez el clúster de PostgreSQL tarda un par de minutos; los pods del
   servidor esperan en su init container `wait-migrated` y el Job de
   migración reintenta hasta que la base responde.
2. `kubectl -n myos get cluster myos-db` → `Cluster in healthy state`.
3. `kubectl -n myos wait --for=condition=complete job/myos-migrate-0-1-0 --timeout=10m`
4. `kubectl -n myos rollout status deploy/myos-server`
5. Certificado: `kubectl -n myos get certificate` → `Ready=True`.
6. Prueba desde fuera:
   - `curl -sS https://<host>/health` → `ok`
   - `curl -sS -o /dev/null -w '%{http_code}\n' https://<host>/ready` → `200`
   - `curl -sS https://<host>/.well-known/assetlinks.json`
   - Inicia sesión por correo desde la app y comprueba que llega el código
     (y que no cae en spam).
7. Backups: `kubectl -n myos get backup` debe mostrar el backup inicial
   `completed`, y el bucket debe tener `myos-db/` con `base/` y `wals/`.

### 8. Cada actualización

1. **Backup antes de migrar**:
   `kubectl cnpg backup myos-db -n myos` (plugin `kubectl-cnpg`) o crea un
   `Backup` con `method: plugin`, y espera a `completed`.
2. Nuevo tag `server-vX.Y.Z`, aprobar, copiar el digest al overlay.
3. Renombra el Job en el overlay (`myos-migrate-X-Y-Z`): los Jobs no se
   pueden modificar.
4. `kubectl apply -k deploy/k3s/overlays/production`. El Job migra; los
   pods nuevos esperan en `wait-migrated` y entran cuando el esquema es el
   suyo; el pod viejo sigue sirviendo hasta entonces (`maxUnavailable: 0`).
5. Las migraciones **solo avanzan** y cada una debe seguir funcionando con
   la versión anterior del servidor (añadir, no borrar ni renombrar lo que
   la versión en marcha lee). Un servidor viejo se niega a arrancar con un
   esquema más nuevo, así que **no hay rollback de imagen** tras una
   migración: se corrige hacia delante o se restaura el backup del paso 1.

### 9. Restaurar (y ensayarlo antes de lanzar)

Recuperación a un instante (PITR) en un clúster nuevo:

```yaml
apiVersion: postgresql.cnpg.io/v1
kind: Cluster
metadata:
  name: myos-db-restored
  namespace: myos
spec:
  instances: 1
  imageName: ghcr.io/cloudnative-pg/postgresql:17
  storage: { size: 10Gi }
  bootstrap:
    recovery:
      source: origin
      recoveryTarget:
        targetTime: "2026-12-31 10:00:00+00"
  externalClusters:
    - name: origin
      plugin:
        name: barman-cloud.cloudnative-pg.io
        parameters:
          barmanObjectName: myos-backups
          serverName: myos-db
```

Después: apunta el servidor al clúster restaurado (o renómbralo), y como
rol de migración ejecuta **`myos-server rotate-epoch`** (por ejemplo con un
Job igual al de migración y `args: ["rotate-epoch"]`). El nuevo epoch hace
que los dispositivos vuelvan a enviar lo que la restauración perdió. Un
clúster restaurado no archiva WAL hasta que le añadas `spec.plugins` con
otro `barmanObjectName` (no reutilices el mismo destino).

- [ ] Ensaya una restauración completa en el VPS antes del lanzamiento.

### 10. Operación diaria

- Logs: `kubectl -n myos logs deploy/myos-server` (JSON, una línea por
  petición con ruta, estado y latencia; nunca tokens, códigos, correos ni
  cuerpos; errores de base de datos solo por SQLSTATE).
- Los jobs (caducidad de permisos, limpieza, purga de cuentas, lápidas) se
  ejecutan cada 10 minutos dentro del servidor; una cuenta cuya purga falla
  se reintenta sola sin bloquear al resto.
- Disco: `kubectl -n myos get pvc`; el clúster pide 10 GiB, amplíalo en el
  `Cluster` si hace falta.
- ntfy propio (opcional): añade el componente al overlay, su DNS
  `push.<dominio>`, y en la app Android de ntfy el usuario elige ese
  servidor. El servidor de Myos le envía como a cualquier distribuidor
  (solo direcciones públicas, por HTTPS): sale por la IP pública del nodo
  y vuelve a entrar por ServiceLB y Traefik, que la NetworkPolicy
  `myos-server` permite (pods de ServiceLB en 80/443, de Traefik en
  8000/8443). ntfy ve todas esas publicaciones como un solo visitante con
  dirección del clúster, así que el componente exime el rango de pods de
  su límite de peticiones (`visitor-request-limit-exempt-hosts`,
  `10.42.0.0/16`; cámbialo si el clúster usa otro `--cluster-cidr`); los
  clientes de fuera conservan su dirección y su límite.

## Lo que queda fuera de esta guía

- iOS (sin cuenta de desarrollador todavía): `MYOS_APPLE_*` vacíos.
- Strava está oculto: no hace falta configurar `MYOS_STRAVA_*`.
- Escalar a más réplicas requiere mover los límites de peticiones a un
  almacén compartido primero.
