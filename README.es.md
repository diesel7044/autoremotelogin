# autoremotelogin

[English](README.md) | [Русский](README.ru.md) | [Deutsch](README.de.md) | Español | [Français](README.fr.md) | [简体中文](README.zh-CN.md)

Versión 3.0.0. Un servicio Rust de un solo archivo que abre sesiones remotas,
las mantiene activas, graba pantallas y ofrece una interfaz web completa y
multilingüe.

## Por qué

macOS solo permite el inicio automático del sistema para un usuario. Esta
herramienta inicia sesión en cualquier número de hosts y cuentas mediante muchos
protocolos y luego se desconecta sin cerrar la sesión. Un supervisor hace ping,
programa accesos, recarga la configuración sin reiniciar y transmite la pantalla
al navegador con control remoto.

## Características

- Un archivo fuente Rust, solo biblioteca estándar, sin proyecto Cargo.
- Compila en macOS y Linux con `rustc --edition 2021 -O`.
- Cliente RFB/VNC propio: ARD tipo 30, VNC Auth clásico (DES) y None.
- Rectángulos incrementales, framebuffer persistente, actualización completa
  periódica y gestión de cambios de tamaño (DesktopSize / ExtendedDesktopSize).
- Más de 40 nombres de protocolo: VNC nativo y envoltorios para SSH, RDP, SPICE,
  HTTP, FTP, SMTP, IMAP, POP3, LDAP, SNMP, SMB, MQTT, Redis, bases de datos,
  herramientas CLI y captura local.
- Acceso tras ping con retardo, jitter, reintentos y cuarentena configurables.
- Autoescritura de la configuración: IP, hostname, IP de Tailscale, IP externa,
  puertos y valores por defecto.
- Escrituras atómicas, copias `.bak` con marca de tiempo, restauración, bloqueo
  y `--dry-run`.
- Recarga de configuración en caliente a intervalo configurable.
- Grabación con ffmpeg: aceleración por hardware, límites de tiempo y tamaño,
  porcentaje de espacio libre, stop por pantalla estática y retención.
- Interfaz web en el puerto 47891, enlazada a `0.0.0.0` por defecto y protegida
  por token: panel, gestión de hosts, editor de configuración, MJPEG en vivo,
  ratón y teclado, capturas, vídeos, registros y seis idiomas.
- Códigos de error estructurados, salida JSON y comandos `doctor`, `repair`,
  `selftest`.

## Instalación

Un comando, sin clonar el repositorio:

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.rs \
  | rustc --edition 2021 -O - -o /usr/local/bin/autoremotelogin
```

Plantilla de configuración comentada:

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.conf.txt \
  -o autoremotelogin.conf.txt
```

La plantilla es opcional: si no hay configuración ni copia de seguridad, el
programa la crea solo desde su plantilla integrada con permisos `0600`.

Verificación:

```
autoremotelogin selftest
autoremotelogin --config autoremotelogin.conf.txt validate
```

## Inicio rápido

```
autoremotelogin help
autoremotelogin --config autoremotelogin.conf.txt host list
autoremotelogin --config autoremotelogin.conf.txt ping mac-build-01
autoremotelogin --config autoremotelogin.conf.txt login mac-build-01
autoremotelogin --config autoremotelogin.conf.txt --progress capture start mac-build-01
autoremotelogin --config autoremotelogin.conf.txt service install
autoremotelogin --config autoremotelogin.conf.txt service start
```

## Acceso a la interfaz web

Escucha en todas las interfaces: `http://HOST:47891/`. **No** está abierta:
`web_auth=true` exige un token de acceso.

- En el primer inicio se genera un token aleatorio, se guarda como `web_token`
  en la configuración, se imprime una vez en stdout y nunca se escribe en el registro.
- Introduzca el token en la pantalla de acceso; el navegador recibe una cookie
  `HttpOnly` y `SameSite=Strict`. `Authorization: Bearer TOKEN` también funciona para scripts; la etiqueta
  `<img>` del MJPEG usa la cookie. El token nunca va en la URL.
- Token propio: `autoremotelogin config set web_token VALUE` o editar
  `web_token` en `[defaults]`. Use solo caracteres alfanuméricos.
- Para escuchar solo en local: `web_bind = 127.0.0.1`.
- Si se expone fuera de una red de confianza, coloque un proxy inverso TLS.
  No desactive `web_auth` cuando escuche en `0.0.0.0`.
- `web_language` define el idioma por defecto (`en`, `ru`, `de`, `es`, `fr`,
  `zh`); se puede cambiar en la cabecera.

## Capturas

Hechas con un host VNC simulado y datos de ejemplo.

![Panel con flujo VNC en vivo](docs/screenshots/web-dashboard.png)

![Panel en ruso](docs/screenshots/web-dashboard-ru.png)

![Editor de configuración y registros](docs/screenshots/web-config-editor.png)

## Endpoints

| Endpoint | Uso |
| --- | --- |
| `GET /` | Panel: hosts, pantalla, entrada, configuración, archivos, registros |
| `GET /login` | Página de acceso |
| `POST /api/login` | Intercambiar token por cookie (cuerpo: `token=`) |
| `POST /api/logout` | Borrar la cookie |
| `GET /stream?host=` | Flujo MJPEG en vivo, `web_fps` de 24 a 60 |
| `GET /shot?host=` | Un JPEG de la sesión en vivo |
| `GET /file?path=` | Servir una captura o vídeo guardado |
| `GET /api/status` | Versión, tiempo activo, hosts, sesiones, errores |
| `GET /api/hosts` | Lista efectiva de hosts en JSON |
| `GET /api/protocols` | Todos los nombres de protocolo |
| `GET /api/specs` | Las 121 opciones con descripción |
| `GET /api/i18n` | Traducciones integradas |
| `GET /api/config/get?host=&key=` | Leer un valor efectivo |
| `GET /api/config/set?host=&key=&value=` | Escribir una clave de forma atómica |
| `GET /api/config/diff` | Diferencias respecto a los valores por defecto |
| `GET /api/reload` | Recargar la configuración de inmediato |
| `GET /api/host/add?host=` | Añadir un bloque de host |
| `GET /api/host/remove?host=` | Quitar un bloque de host |
| `GET /api/ping?host=` | Iniciar ping |
| `GET /api/login?host=` | Iniciar tarea de acceso |
| `GET /api/capture?host=` | Iniciar grabación |
| `GET /api/screenshot?host=` | Guardar captura JPEG |
| `GET /api/discover?host=` | Descubrir IP DNS, Tailscale y externa |
| `POST /api/autologin` | Añadir host y entrar; `pass` va en el cuerpo |
| `GET /api/click?host=&x=&y=&button=1` | Enviar evento de puntero VNC |
| `GET /api/key?host=&text=abc` | Enviar teclas |
| `GET /api/files?kind=screenshot` | Listar JPEG |
| `GET /api/files?kind=video` | Listar MP4 |
| `GET /api/logs?lines=80` | Ver el final del registro |
| `GET /api/errors` | Catálogo de códigos de error |

Todos los endpoints salvo `/login` y `/api/login` requieren autenticación.

La pantalla en vivo es un flujo MJPEG real: un proceso ffmpeg de larga duración
por host alimenta una respuesta multipart. El navegador muestra
`/stream?host=...` directamente, sin temporizador de sondeo. `web_fps` vale 24
por defecto y se puede subir a 60; `capture_fps` aplica igual a MP4. VNC usa
rectángulos incrementales y un framebuffer persistente, pide una actualización
completa cada `vnc_full_refresh_seconds` (30) y reinicia el framebuffer y el
codificador cuando cambia el tamaño. Los fotogramas sin cambios no se recodifican.
Los clics y el texto van a la misma sesión VNC. `/shot` sigue disponible para
una sola captura JPEG.

## Configuración

UTF-8 con claves ASCII. `[defaults]` contiene todas las variables; los bloques
`[host "name"]` solo sobrescriben las diferencias.

```
[defaults]
protocol = vnc
auth_type = ard30
web_enabled = true
web_bind = 0.0.0.0
web_port = 47891
web_auth = true
web_token = replace-with-your-token
web_language = es
web_fps = 24
vnc_full_refresh_seconds = 30

[host "mac-01"]
protocol = vnc
auth_type = ard30
host = 192.0.2.11
port = 5900
username = builder
password_env = VNC_BUILDER
```

Las direcciones de la plantilla son valores de documentación RFC 5737.

Variables importantes: `protocol`, `auth_type`, `host`, `hostname`, `port`,
`username`, `password`; `password_env`, `password_file`, `ssh_key_path` para
secretos fuera del archivo; `ping_*`, `login_delay`, `jitter`,
`disconnect_delay`, `retries`; `config_*`, `capture_*`, `rdp_*`; y
`web_enabled`, `web_bind`, `web_port`, `web_auth`, `web_insecure`, `web_token`, `web_language`,
`web_fps`, `vnc_full_refresh_seconds`.

- `active_hours`, `timezone`, `notify_webhook`, `config_auto_write`, `enable_autoconfig`, `max_parallel` controlan o informan de la actividad.

`autoremotelogin help` muestra las 121 variables con descripciones.

## Comandos

```
help, version, validate, status, doctor, repair, errors, selftest
service run|install|uninstall|start|stop|restart|status
config show|get|set|unset|diff|reload|backup|restore|reset|template|audit
host list|add|remove|show|enable|disable
protocol list|info NAME
login NAME, logout NAME, autologin NAME PROTO USER PASS [PORT]
ping NAME, discover NAME
capture start NAME|stop|status
schedule list|add RULE NAME|remove NAME
```

Banderas globales: `--config PATH`, `--dry-run`, `--progress`, `--json`,
`--verbose`, `--quiet`.

## Protocolos

Nativos: `vnc`, `ard`, `rfb`, `proxmox`, `vmware` con ARD tipo 30, VNC Auth
(tipo 2) o None.

Envoltorios: `ssh`, `sftp`, `scp`, `x11`, `rdp`, `xrdp`, `smb`, `spice`,
`http`, `https`, `redfish`, `ipmi`, `ldap`, `ldaps`, `ftp`, `ftps`, `smtp`,
`smtps`, `imap`, `imaps`, `pop3`, `pop3s`, `webdav`, `winrm`, `snmp`, `telnet`,
`serial`, `mqtt`, `redis`, `postgres`, `mysql`, `nx`, `ssm`, `gcloud`, `tsh`,
`mosh`, `docker`, `kubectl`, `exec`.

`capture_source=local` graba la pantalla local mediante ffmpeg. Cada envoltorio
necesita su cliente (`xfreerdp`, `ssh`, `curl`, `spicy`, `smbclient`,
`mosquitto_pub`, `redis-cli`, `psql`, `mysql`).

## Arquitectura

```mermaid
flowchart LR
  A[config txt] --> B[service loop]
  B --> C[ping scheduler]
  B --> D[login adapters]
  B --> E[capture workers]
  B --> F[web UI 47891]
  F --> D
  F --> G[JPEG screen]
  F --> H[pointer and keys]
  D --> I[(remote hosts)]
  E --> J[(mp4 and jpg)]
  B --> K[(logs and state)]
```

## Errores y reparación

Cada error tiene un código simbólico y un estado de salida; el modo JSON muestra
el registro completo. `doctor` comprueba configuración, ffmpeg y clientes.
`repair` restaura desde `.bak` o recrea la configuración cuando
`auto_repair=true`. Las escrituras usan bloqueo, copia con marca de tiempo y
renombrado atómico.

## Licencias

El código Rust es original y usa solo la biblioteca estándar. Los clientes y
ffmpeg se lanzan como procesos separados, nunca se enlazan. El ffmpeg de
Homebrew (GPL-3) es solo una herramienta. Se evitó deliberadamente el código
MPL-2.0. Las traducciones son datos dentro del archivo fuente.

## Pruebas

```
./autoremotelogin selftest
```

El autotest verifica MD5, AES-128, DES, exponenciación modular, vectores DH
grandes y análisis de la configuración. Los servidores RFB simulados cubren
acceso ARD, VNC Auth, grabación, parada por pantalla estática, bucle del
servicio, recarga en caliente, autenticación web, traducciones, actualización
completa, cambio de tamaño, JPEG en vivo, entrada remota y edición de la
configuración.

## Traducción

El archivo canónico es `README.md`. Las traducciones están en la raíz como
`README.<código>.md` y siguen el mismo orden de secciones. Las cadenas de la
interfaz están como JSON en `I18N_JSON` dentro de `autoremotelogin.rs`; un
idioma nuevo se añade allí y en `UI_LANGS`. Los comandos, claves y bloques de
código se mantienen en inglés en todas las traducciones.
