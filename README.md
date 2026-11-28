# autoremotelogin

Version 2.2.0. A single-file Rust service that opens and keeps remote sessions
alive, records screens, and exposes a full web UI for control.

## Why

macOS allows system autologin for only one user. This tool logs into any number
of hosts and accounts over many protocols, then disconnects without ending the
session. A supervisor pings hosts, schedules logins, reloads config without a
restart, and can stream the screen into a browser.

## Features

- One Rust source file, standard library only, no Cargo project.
- Builds on macOS and Linux with `rustc --edition 2021 -O`.
- Native RFB/VNC client: ARD type 30, classic VNC Auth (DES), and None.
- 40+ protocol names: native VNC plus wrappers for SSH, RDP, SPICE, HTTP, FTP,
  SMTP, IMAP, POP3, LDAP, SNMP, SMB, MQTT, Redis, databases, CLI tools, and
  local screen capture.
- Ping-to-login with configurable delay, jitter, retries, quarantine.
- Config self-write after successful login: IP, hostname, Tailscale IP,
  external IP, ports and defaults.
- Atomic config writes, `.bak` files, restore, lock file, dry-run diff.
- Hot config reload on a configurable interval.
- ffmpeg recording with hardware acceleration detection, time and size limits,
  free-space percent, periodic disk checks, static-screen stop, retention.
- Web UI on port 47891: dashboard, host manager, config editor, live JPEG
  screen, mouse and keyboard input, screenshots, videos, logs.
- Structured error codes, JSON output, doctor, repair, selftest.

## Install

One command, no repository clone required:

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.rs \
  | rustc --edition 2021 -O - -o /usr/local/bin/autoremotelogin
```

Get the annotated config template:

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.conf.txt \
  -o autoremotelogin.conf.txt
```

The template step is optional. When the config file is missing and no backup
exists, the program creates the config itself from its embedded template.

Verify the build:

```
autoremotelogin selftest
autoremotelogin --config autoremotelogin.conf.txt validate
```

## Quick start

```
autoremotelogin help
autoremotelogin --config autoremotelogin.conf.txt host list
autoremotelogin --config autoremotelogin.conf.txt ping mac-build-01
autoremotelogin --config autoremotelogin.conf.txt login mac-build-01
autoremotelogin --config autoremotelogin.conf.txt --progress capture start mac-build-01
autoremotelogin --config autoremotelogin.conf.txt service install
autoremotelogin --config autoremotelogin.conf.txt service start
```

The web UI is then at `http://127.0.0.1:47891/`. Change `web_port` in the
config if that port is taken.

## Web UI

| Endpoint | Purpose |
| --- | --- |
| `GET /` | Dashboard with hosts, screen, input, config editor, files, logs |
| `GET /stream?host=` | Live MJPEG stream at web_fps, 24 to 60 fps |
| `GET /api/status` | Version, uptime, host count, sessions, errors |
| `GET /api/hosts` | Effective host list as JSON |
| `GET /api/protocols` | All protocol names |
| `GET /api/config/get?host=&key=` | Read one effective value |
| `GET /api/config/set?host=&key=&value=` | Write one config key, atomic |
| `GET /api/config/diff` | Defaults versus host overrides |
| `GET /api/host/add?host=` | Add a host block |
| `GET /api/host/remove?host=` | Remove a host block |
| `GET /api/host/enable?host=&value=true` | Enable or disable a host |
| `GET /api/ping?host=` | Start a ping probe |
| `GET /api/login?host=` | Start a login task |
| `GET /api/capture?host=` | Start a recording task |
| `GET /api/screenshot?host=` | Save a JPEG screenshot |
| `GET /api/discover?host=` | DNS, Tailscale and external IP discovery |
| `GET /api/autologin?host=&protocol=&user=&pass=` | Add a host and discover its addresses |
| `GET /api/click?host=&x=&y=&button=1` | Send a VNC pointer event |
| `GET /api/key?host=&text=abc` | Send key events |
| `GET /api/key?host=&keysym=ff0d` | Send one keysym, for example Return |
| `GET /api/files?kind=screenshot` | List saved JPEG files |
| `GET /api/files?kind=video` | List saved MP4 files |
| `GET /file?path=` | Serve a saved screenshot or video |
| `GET /api/logs?lines=80` | Tail the log file |
| `GET /api/errors` | Error code catalog |

The live screen is a real MJPEG stream: one long-lived ffmpeg process per host
feeds JPEG frames into a multipart HTTP response. The browser renders
`/stream?host=...` directly, no polling timer. `web_fps` defaults to 24 and can
be raised to 60; `capture_fps` has the same range for MP4 recording. VNC uses
incremental rectangle updates and a persistent framebuffer, so only changed
pixels are decoded. Clicking the image sends pointer events and the text field
sends key events to the same VNC session. `/shot` remains available for a
single saved JPEG screenshot.

## Configuration

The config is a plain ASCII text file. `[defaults]` holds every variable with
a default value. `[host "name"]` blocks override only what is different.

```
[defaults]
protocol = vnc
auth_type = ard30
ping_interval = 60
login_delay = 60
disconnect_delay = 0
web_enabled = true
web_port = 47891

[host "mac-01"]
protocol = vnc
auth_type = ard30
hostname = mac-01.example.test
host = 192.0.2.11
port = 5900
username = builder
password_env = VNC_BUILDER
```

All addresses in the shipped template are RFC 5737 documentation values.

Important variables:

- `protocol`, `auth_type`, `host`, `hostname`, `port`, `username`, `password`.
- `password_env`, `password_file`, `ssh_key_path` for secrets outside the file.
- `ping_method`, `ping_interval`, `ping_timeout`, `login_delay`, `jitter`.
- `disconnect_delay`, `disconnect_mode`, `retries`, `retry_backoff`.
- `config_reload_interval`, `config_auto_write`, `config_auto_restore`.
- `log_dir`, `state_dir`, `tmp_dir`, `lock_dir`, `log_rotate_mb`, `log_redact`.
- `capture_source`, `capture_path`, `capture_hwaccel`, `capture_fps`,
  `capture_max_seconds`, `capture_max_mb`, `capture_free_space_percent`,
  `capture_check_every_mb`, `capture_static_seconds`, `capture_retention_days`.
- `web_enabled`, `web_bind`, `web_port`, `web_fps`.
- `rdp_*` for the full xfreerdp feature set: auth, domain, gateway, size,
  color depth, audio, clipboard, drive, printer, smartcard, seamless app,
  keyboard, timezone, fonts, wallpaper, drag, compression, log level, extras.

Run `autoremotelogin help` for all 115 variables with descriptions.

## Commands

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

Global flags: `--config PATH`, `--dry-run`, `--progress`, `--json`,
`--verbose`, `--quiet`.

## Protocols

Native: `vnc`, `ard`, `rfb`, `proxmox`, `vmware` with ARD type 30, VNC Auth
(type 2) or None.

Wrappers: `ssh`, `sftp`, `scp`, `x11`, `rdp`, `xrdp`, `smb`, `spice`, `http`,
`https`, `redfish`, `ipmi`, `ldap`, `ldaps`, `ftp`, `ftps`, `smtp`, `smtps`,
`imap`, `imaps`, `pop3`, `pop3s`, `webdav`, `winrm`, `snmp`, `telnet`,
`serial`, `mqtt`, `redis`, `postgres`, `mysql`, `nx`, `ssm`, `gcloud`, `tsh`,
`mosh`, `docker`, `kubectl`, `exec`.

`capture_source=local` records the local screen through ffmpeg.

A wrapper needs its client installed, for example `xfreerdp`, `ssh`, `curl`,
`spicy`, `smbclient`, `mosquitto_pub`, `redis-cli`, `psql`, or `mysql`.
Missing clients produce a clear `E_PROTO_UNSUPPORTED` error with a hint.

## Architecture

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

## Errors and repair

Every failure has a symbolic code and exit status. JSON mode prints the full
record. `doctor` checks config, ffmpeg and client availability. `repair`
restores the config from `.bak` or recreates it from the template when
`auto_repair=true`. Config writes use a lock file, a timestamped backup and an
atomic rename.

## License notes

The Rust source is original and uses only the standard library. External
clients and ffmpeg are spawned as separate processes and are never linked
into the binary. The GPL-3 ffmpeg build from Homebrew is used only as a tool.
MPL-2.0 code was deliberately avoided.

## Tests

```
./autoremotelogin selftest
```

The selftest checks MD5, AES-128, DES, modular exponentiation, big-integer DH
vectors and config parsing. Mock RFB servers in the development environment
cover ARD login, VNC Auth login, recording, static-screen stop, the service
loop, hot reload, web UI, live JPEG, remote input and config edits.
