# autoremotelogin

[English](README.md) | [Русский](README.ru.md) | Deutsch | [Español](README.es.md) | [Français](README.fr.md) | [简体中文](README.zh-CN.md)

Version 3.0.0. Ein Ein-Datei-Rust-Dienst, der entfernte Sitzungen öffnet,
offen hält, Bildschirme aufzeichnet und eine vollständige mehrsprachige
Web-Oberfläche bietet.

## Warum

macOS erlaubt die systemweite Auto-Anmeldung nur für einen Benutzer. Dieses
Werkzeug meldet sich bei beliebig vielen Hosts und Konten über viele Protokolle
an und trennt danach die Verbindung, ohne die Sitzung zu beenden. Ein
Supervisor pingt Hosts, plant Anmeldungen, lädt die Konfiguration ohne Neustart
neu und überträgt den Bildschirm in den Browser – mit Fernsteuerung.

## Funktionen

- Eine Rust-Quelldatei, nur Standardbibliothek, kein Cargo-Projekt.
- Baut unter macOS und Linux mit `rustc --edition 2021 -O`.
- Eigener RFB/VNC-Client: ARD Typ 30, klassisches VNC Auth (DES) und None.
- Inkrementelle Rechtecke, dauerhafter Framebuffer, periodische Vollauffrischung
  und Reaktion auf Größenänderungen (DesktopSize / ExtendedDesktopSize).
- 40+ Protokollnamen: natives VNC sowie Wrapper für SSH, RDP, SPICE, HTTP, FTP,
  SMTP, IMAP, POP3, LDAP, SNMP, SMB, MQTT, Redis, Datenbanken, CLI und lokale
  Bildschirmaufzeichnung.
- Anmeldung nach Ping mit konfigurierbarer Verzögerung, Jitter, Versuchen und
  Quarantäne.
- Selbstschreibende Konfiguration nach erfolgreicher Anmeldung: IP, Hostname,
  Tailscale-IP, externe IP, Ports und Standardwerte.
- Atomare Konfigurationsschreibvorgänge, `.bak`-Dateien mit Zeitstempel,
  Wiederherstellung, Lockdatei und `--dry-run`.
- Hot-Reload der Konfiguration in konfigurierbarem Intervall.
- ffmpeg-Aufzeichnung mit Erkennung Hardwarebeschleunigung, Zeit- und
  Größenlimits, freiem Speicheranteil, Datenträgerprüfung, Stopp bei statischem
  Bild und Aufbewahrungsfrist.
- Web-Oberfläche auf Port 47891, standardmäßig an `0.0.0.0` gebunden und durch
  ein Token geschützt: Dashboard, Hostverwaltung, Konfigurationseditor,
  Live-MJPEG-Bild, Maus- und Tastatureingabe, Bilder, Videos, Logs, sechs
  Oberflächensprachen.
- Strukturierte Fehlercodes, JSON-Ausgabe sowie `doctor`, `repair`, `selftest`.

## Installation

Ein Befehl, kein Klonen nötig:

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.rs \
  | rustc --edition 2021 -O - -o /usr/local/bin/autoremotelogin
```

Kommentierte Konfigurationsvorlage:

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.conf.txt \
  -o autoremotelogin.conf.txt
```

Die Vorlage ist optional: fehlt die Konfiguration und gibt es kein Backup,
erstellt das Programm sie selbst aus der eingebetteten Vorlage mit Modus `0600`.

Build prüfen:

```
autoremotelogin selftest
autoremotelogin --config autoremotelogin.conf.txt validate
```

## Schnellstart

```
autoremotelogin help
autoremotelogin --config autoremotelogin.conf.txt host list
autoremotelogin --config autoremotelogin.conf.txt ping mac-build-01
autoremotelogin --config autoremotelogin.conf.txt login mac-build-01
autoremotelogin --config autoremotelogin.conf.txt --progress capture start mac-build-01
autoremotelogin --config autoremotelogin.conf.txt service install
autoremotelogin --config autoremotelogin.conf.txt service start
```

## Web-Zugriff

Die Oberfläche lauscht standardmäßig auf allen Schnittstellen:
`http://HOST:47891/`. Sie ist **nicht** offen: `web_auth=true` verlangt ein
Zugriffstoken.

- Beim ersten Start wird ein zufälliges Token erzeugt, als `web_token` in die
  Konfiguration geschrieben, einmal auf stdout ausgegeben und nicht in die Logdatei geschrieben.
- Token auf der Anmeldeseite eingeben; der Browser erhält einen `HttpOnly`-,
  `SameSite=Strict`-Cookie. Für Skripte funktioniert `Authorization: Bearer TOKEN`;
  die MJPEG-`<img>`-Quelle nutzt den Cookie. Der Token steht nie in einer URL.
- Eigenes Token: `autoremotelogin config set web_token VALUE` oder `web_token`
  in `[defaults]` ändern. Nur alphanumerische Zeichen verwenden.
- Für einen Loopback-only-Listener: `web_bind = 127.0.0.1`.
- Außerhalb vertrauter Netze einen TLS-Reverseproxymer davor setzen. `web_auth`
  nicht deaktivieren, solange an `0.0.0.0` gebunden wird.
- `web_language` legt die Standardsprache fest (`en`, `ru`, `de`, `es`, `fr`,
  `zh`); umgeschaltet wird in der Kopfzeile.

## Bildschirmfotos

Aufgenommen mit einem Mock-VNC-Host und Beispieldaten.

![Dashboard mit live VNC-Stream](docs/screenshots/web-dashboard.png)

![Dashboard auf Russisch](docs/screenshots/web-dashboard-ru.png)

![Konfigurationseditor und Protokolle](docs/screenshots/web-config-editor.png)

## Endpunkte

| Endpunkt | Zweck |
| --- | --- |
| `GET /` | Dashboard mit Hosts, Bild, Eingabe, Konfig, Dateien, Logs |
| `GET /login` | Anmeldeseite |
| `POST /api/login` | Token gegen Session-Cookie tauschen (Body: `token=`) |
| `POST /api/logout` | Cookie entfernen |
| `GET /stream?host=` | Live-MJPEG mit `web_fps`, 24 bis 60 fps |
| `GET /shot?host=` | Ein JPEG aus der laufenden Sitzung |
| `GET /file?path=` | Gespeichertes Bild oder Video ausliefern |
| `GET /api/status` | Version, Laufzeit, Hosts, Sitzungen, Fehler |
| `GET /api/hosts` | Wirksame Hostliste als JSON |
| `GET /api/protocols` | Alle Protokollnamen |
| `GET /api/specs` | Alle 121 Einstellungen mit Beschreibung |
| `GET /api/i18n` | Eingebettete Übersetzungen |
| `GET /api/config/get?host=&key=` | Einen wirksamen Wert lesen |
| `GET /api/config/set?host=&key=&value=` | Einen Schlüssel atomar schreiben |
| `GET /api/config/diff` | Abweichungen von den Defaults |
| `GET /api/reload` | Konfiguration sofort neu laden |
| `GET /api/host/add?host=` | Host-Block hinzufügen |
| `GET /api/host/remove?host=` | Host-Block entfernen |
| `GET /api/ping?host=` | Ping starten |
| `GET /api/login?host=` | Anmeldeaufgabe starten |
| `GET /api/capture?host=` | Aufzeichnung starten |
| `GET /api/screenshot?host=` | JPEG speichern |
| `GET /api/discover?host=` | DNS-, Tailscale- und externe IP-Ermittlung |
| `POST /api/autologin` | Host hinzufügen und anmelden; `pass` im Body |
| `GET /api/click?host=&x=&y=&button=1` | VNC-Zeigerereignis senden |
| `GET /api/key?host=&text=abc` | Tastatureingaben senden |
| `GET /api/files?kind=screenshot` | JPEG-Dateien auflisten |
| `GET /api/files?kind=video` | MP4-Dateien auflisten |
| `GET /api/logs?lines=80` | Log anzeigen |
| `GET /api/errors` | Fehlercode-Katalog |

Alle Endpunkte außer `/login` und `/api/login` benötigen Authentifizierung.

Das Live-Bild ist ein echter MJPEG-Strom: ein langlebiger ffmpeg-Prozess pro
Host liefert JPEG-Bilder in eine multipart-Antwort. Der Browser zeigt
`/stream?host=...` direkt an, ohne Polling-Timer. `web_fps` beträgt standardmäßig
24 und ist auf 60 erhöhbar; `capture_fps` gilt entsprechend für MP4. VNC nutzt
inkrementelle Rechtecke und einen dauerhaften Framebuffer, fordert alle
`vnc_full_refresh_seconds` (30) eine Vollauffrischung an und startet bei einer
Größenänderung den Framebuffer und den Encoder neu. Unveränderte Bilder werden
nicht neu kodiert. Klicks und Texteingaben gehen an dieselbe VNC-Sitzung.
`/shot` bleibt für ein einzelnes gespeichertes JPEG.

## Konfiguration

Die Konfiguration ist eine UTF-8-Textdatei mit ASCII-Schlüsseln. `[defaults]`
enthält alle Variablen mit Standardwerten, `[host "name"]` überschreibt nur
Abweichungen.

```
[defaults]
protocol = vnc
auth_type = ard30
web_enabled = true
web_bind = 0.0.0.0
web_port = 47891
web_auth = true
web_token = replace-with-your-token
web_language = de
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

Alle Adressen in der Vorlage sind Dokumentationswerte nach RFC 5737.

Wichtige Variablen: `protocol`, `auth_type`, `host`, `hostname`, `port`,
`username`, `password`; `password_env`, `password_file`, `ssh_key_path` für
Geheimnisse außerhalb der Datei; `ping_*`, `login_delay`, `jitter`,
`disconnect_delay`, `retries`; `config_*`, `capture_*`, `rdp_*` sowie
`web_enabled`, `web_bind`, `web_port`, `web_auth`, `web_insecure`, `web_token`, `web_language`,
`web_fps`, `vnc_full_refresh_seconds`.

- `active_hours`, `timezone`, `notify_webhook`, `config_auto_write`, `enable_autoconfig`, `max_parallel` steuern oder melden Aufgabenaktivität.

`autoremotelogin help` zeigt alle 121 Variablen mit Beschreibungen.

## Befehle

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

Globale Flags: `--config PATH`, `--dry-run`, `--progress`, `--json`,
`--verbose`, `--quiet`.

## Protokolle

Nativ: `vnc`, `ard`, `rfb`, `proxmox`, `vmware` mit ARD Typ 30, VNC Auth
(Typ 2) oder None.

Wrapper: `ssh`, `sftp`, `scp`, `x11`, `rdp`, `xrdp`, `smb`, `spice`, `http`,
`https`, `redfish`, `ipmi`, `ldap`, `ldaps`, `ftp`, `ftps`, `smtp`, `smtps`,
`imap`, `imaps`, `pop3`, `pop3s`, `webdav`, `winrm`, `snmp`, `telnet`,
`serial`, `mqtt`, `redis`, `postgres`, `mysql`, `nx`, `ssm`, `gcloud`, `tsh`,
`mosh`, `docker`, `kubectl`, `exec`.

`capture_source=local` zeichnet den lokalen Bildschirm über ffmpeg auf. Wrapper
benötigen den jeweiligen Client (`xfreerdp`, `ssh`, `curl`, `spicy`,
`smbclient`, `mosquitto_pub`, `redis-cli`, `psql`, `mysql`).

## Architektur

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

## Fehler und Reparatur

Jeder Fehler hat einen symbolischen Code und Exit-Status; JSON-Modus zeigt den
vollständigen Datensatz. `doctor` prüft Konfiguration, ffmpeg und Clients.
`repair` stellt die Konfiguration aus `.bak` wieder her oder erzeugt sie bei
`auto_repair=true` neu. Schreibvorgänge nutzen Lockdatei, Zeitstempel-Backup und
atomare Umbenennung.

## Lizenzen

Der Rust-Code ist eigenständig und nutzt nur die Standardbibliothek. Externe
Clients und ffmpeg werden als Prozesse gestartet, nie gelinkt. Die Homebrew-
ffmpeg-Version (GPL-3) dient nur als Werkzeug. MPL-2.0-Code wurde bewusst
vermieden. UI-Übersetzungen sind Daten in der Quelldatei.

## Tests

```
./autoremotelogin selftest
```

Der Selbsttest prüft MD5, AES-128, DES, modulare Exponentiation, große DH-Vektoren
und Konfigurationsparsing. Mock-RFB-Server in der Entwicklungsumgebung decken
ARD-Login, VNC Auth, Aufzeichnung, Stopp bei statischem Bild, Dienstschleife,
Hot-Reload, Web-Authentifizierung, Übersetzungen, Vollauffrischung,
Größenänderung, Live-JPEG, Fern Eingaben und Konfigurationsänderungen ab.

## Übersetzen

Kanonisch ist `README.md`. Übersetzungen liegen im Repository-Stamm als
`README.<code>.md` und folgen derselben Abschnittsreihenfolge. UI-Zeichenketten
stehen als JSON in `I18N_JSON` in `autoremotelogin.rs`; eine neue Sprache wird
dort und in `UI_LANGS` ergänzt. Befehle, Konfigurationsschlüssel und Codeblöcke
bleiben in allen Übersetzungen englisch.
