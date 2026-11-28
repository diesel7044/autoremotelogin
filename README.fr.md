# autoremotelogin

[English](README.md) | [Русский](README.ru.md) | [Deutsch](README.de.md) | [Español](README.es.md) | Français | [简体中文](README.zh-CN.md)

Version 3.0.0. Service Rust en un seul fichier qui ouvre des sessions
distancielles, les maintient actives, enregistre l'écran et propose une
interface web complète et multilingue.

## Pourquoi

macOS n'autorise la connexion automatique système que pour un seul utilisateur.
Cet outil se connecte à autant d'hôtes et de comptes que nécessaire via de
nombreux protocoles, puis se déconnecte sans terminer la session. Un superviseur
teste la disponibilité, planifie les connexions, recharge la configuration sans
redémarrage et diffuse l'écran dans le navigateur avec contrôle à distance.

## Fonctionnalités

- Un seul fichier source Rust, bibliothèque standard uniquement, sans projet Cargo.
- Compile sur macOS et Linux avec `rustc --edition 2021 -O`.
- Client RFB/VNC natif : ARD type 30, VNC Auth classique (DES) et None.
- Rectangles incrémentaux, framebuffer persistant, rafraîchissement complet
  périodique et gestion des changements de taille (DesktopSize /
  ExtendedDesktopSize).
- Plus de 40 noms de protocoles : VNC natif et wrappers pour SSH, RDP, SPICE,
  HTTP, FTP, SMTP, IMAP, POP3, LDAP, SNMP, SMB, MQTT, Redis, bases de données,
  outils CLI et capture locale.
- Connexion après ping avec délai, jitter, tentatives et quarantaine configurables.
- Réécriture de la configuration après connexion : IP, hostname, IP Tailscale,
  IP publique, ports et valeurs par défaut.
- Écritures atomiques, sauvegardes `.bak` horodatées, restauration, verrou et
  `--dry-run`.
- Rechargement de la configuration à chaud à intervalle configurable.
- Enregistrement ffmpeg : accélération matérielle, limites de temps et de taille,
  pourcentage d'espace libre, contrôles disque, arrêt sur écran statique et
  rétention.
- Interface web sur le port 47891, liée à `0.0.0.0` par défaut et protégée par
  jeton : tableau de bord, gestion des hôtes, éditeur de configuration, MJPEG en
  direct, souris et clavier, captures, vidéos, journaux et six langues.
- Codes d'erreur structurés, sortie JSON et commandes `doctor`, `repair`,
  `selftest`.

## Installation

Une commande, sans clonage :

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.rs \
  | rustc --edition 2021 -O - -o /usr/local/bin/autoremotelogin
```

Modèle de configuration commenté :

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.conf.txt \
  -o autoremotelogin.conf.txt
```

Le modèle est facultatif : sans configuration ni sauvegarde, le programme crée
lui-même le fichier depuis son modèle intégré en mode `0600`.

Vérification :

```
autoremotelogin selftest
autoremotelogin --config autoremotelogin.conf.txt validate
```

## Démarrage rapide

```
autoremotelogin help
autoremotelogin --config autoremotelogin.conf.txt host list
autoremotelogin --config autoremotelogin.conf.txt ping mac-build-01
autoremotelogin --config autoremotelogin.conf.txt login mac-build-01
autoremotelogin --config autoremotelogin.conf.txt --progress capture start mac-build-01
autoremotelogin --config autoremotelogin.conf.txt service install
autoremotelogin --config autoremotelogin.conf.txt service start
```

## Accès à l'interface web

Elle écoute sur toutes les interfaces : `http://HOST:47891/`. Elle n'est **pas**
ouverte : `web_auth=true` exige un jeton d'accès.

- Au premier démarrage, un jeton aléatoire est généré, enregistré comme
  `web_token` dans la configuration, affiché une seule fois sur stdout et jamais écrit dans le journal.
- Saisissez le jeton sur l'écran de connexion ; le navigateur reçoit un cookie
  `HttpOnly` et `SameSite=Strict`. `Authorization: Bearer TOKEN` fonctionne pour les scripts ; la balise `<img>`
  MJPEG utilise le cookie. Le jeton n'apparaît jamais dans une URL.
- Votre propre jeton : `autoremotelogin config set web_token VALUE` ou modifier
  `web_token` dans `[defaults]`. Utilisez des caractères alphanumériques.
- Pour n'écouter que sur la boucle locale : `web_bind = 127.0.0.1`.
- Au-delà d'un réseau de confiance, placez un proxy inverse TLS. Ne désactivez
  pas `web_auth` avec une liaison `0.0.0.0`.
- `web_language` définit la langue par défaut (`en`, `ru`, `de`, `es`, `fr`,
  `zh`) ; le sélecteur se trouve dans l'en-tête.

## Captures d'écran

Prises sur un hôte VNC simulé avec des données d'exemple.

![Tableau de bord avec flux VNC en direct](docs/screenshots/web-dashboard.png)

![Tableau de bord en russe](docs/screenshots/web-dashboard-ru.png)

![Éditeur de configuration et journaux](docs/screenshots/web-config-editor.png)

## Points d'accès

| Point d'accès | Rôle |
| --- | --- |
| `GET /` | Tableau de bord : hôtes, écran, saisie, config, fichiers, journaux |
| `GET /login` | Page de connexion |
| `POST /api/login` | Échanger un jeton contre un cookie (corps : `token=`) |
| `POST /api/logout` | Supprimer le cookie |
| `GET /stream?host=` | Flux MJPEG en direct, `web_fps` de 24 à 60 |
| `GET /shot?host=` | Un JPEG de la session en cours |
| `GET /file?path=` | Servir une capture ou une vidéo enregistrée |
| `GET /api/status` | Version, durée, hôtes, sessions, erreurs |
| `GET /api/hosts` | Liste effective des hôtes en JSON |
| `GET /api/protocols` | Tous les noms de protocoles |
| `GET /api/specs` | Les 121 paramètres avec descriptions |
| `GET /api/i18n` | Traductions intégrées |
| `GET /api/config/get?host=&key=` | Lire une valeur effective |
| `GET /api/config/set?host=&key=&value=` | Écrire une clé de façon atomique |
| `GET /api/config/diff` | Écarts par rapport aux valeurs par défaut |
| `GET /api/reload` | Recharger immédiatement la configuration |
| `GET /api/host/add?host=` | Ajouter un bloc d'hôte |
| `GET /api/host/remove?host=` | Supprimer un bloc d'hôte |
| `GET /api/ping?host=` | Lancer un ping |
| `GET /api/login?host=` | Lancer une tâche de connexion |
| `GET /api/capture?host=` | Lancer un enregistrement |
| `GET /api/screenshot?host=` | Enregistrer une capture JPEG |
| `GET /api/discover?host=` | Découvrir les IP DNS, Tailscale et publique |
| `POST /api/autologin` | Ajouter un hôte et se connecter ; `pass` dans le corps |
| `GET /api/click?host=&x=&y=&button=1` | Envoyer un événement de pointeur VNC |
| `GET /api/key?host=&text=abc` | Envoyer des touches |
| `GET /api/files?kind=screenshot` | Lister les JPEG |
| `GET /api/files?kind=video` | Lister les MP4 |
| `GET /api/logs?lines=80` | Afficher la fin du journal |
| `GET /api/errors` | Catalogue des codes d'erreur |

Tous les points d'accès sauf `/login` et `/api/login` exigent une authentification.

L'écran en direct est un vrai flux MJPEG : un processus ffmpeg de longue durée
par hôte alimente une réponse multipart. Le navigateur affiche
`/stream?host=...` directement, sans minuteur d'interrogation. `web_fps` vaut 24
par défaut et peut monter à 60 ; `capture_fps` s'applique de même à MP4. VNC
utilise des rectangles incrémentaux et un framebuffer persistant, demande un
rafraîchissement complet toutes les `vnc_full_refresh_seconds` (30) et recrée le
framebuffer et l'encodeur lors d'un changement de taille. Les images inchangées
ne sont pas réencodées. Clics et texte vont à la même session VNC. `/shot` reste
disponible pour une capture JPEG unique.

## Configuration

Fichier UTF-8 aux clés ASCII. `[defaults]` contient toutes les variables ; les
blocs `[host "name"]` ne surchargent que les différences.

```
[defaults]
protocol = vnc
auth_type = ard30
web_enabled = true
web_bind = 0.0.0.0
web_port = 47891
web_auth = true
web_token = replace-with-your-token
web_language = fr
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

Toutes les adresses du modèle sont des valeurs de documentation RFC 5737.

Variables importantes : `protocol`, `auth_type`, `host`, `hostname`, `port`,
`username`, `password` ; `password_env`, `password_file`, `ssh_key_path` pour
les secrets hors du fichier ; `ping_*`, `login_delay`, `jitter`,
`disconnect_delay`, `retries` ; `config_*`, `capture_*`, `rdp_*` ; et
`web_enabled`, `web_bind`, `web_port`, `web_auth`, `web_insecure`, `web_token`, `web_language`,
`web_fps`, `vnc_full_refresh_seconds`.

- `active_hours`, `timezone`, `notify_webhook`, `config_auto_write`, `enable_autoconfig`, `max_parallel` contrôlent ou signalent l'activité.

`autoremotelogin help` affiche les 121 variables avec descriptions.

## Commandes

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

Options globales : `--config PATH`, `--dry-run`, `--progress`, `--json`,
`--verbose`, `--quiet`.

## Protocoles

Natif : `vnc`, `ard`, `rfb`, `proxmox`, `vmware` avec ARD type 30, VNC Auth
(type 2) ou None.

Wrappers : `ssh`, `sftp`, `scp`, `x11`, `rdp`, `xrdp`, `smb`, `spice`, `http`,
`https`, `redfish`, `ipmi`, `ldap`, `ldaps`, `ftp`, `ftps`, `smtp`, `smtps`,
`imap`, `imaps`, `pop3`, `pop3s`, `webdav`, `winrm`, `snmp`, `telnet`, `serial`,
`mqtt`, `redis`, `postgres`, `mysql`, `nx`, `ssm`, `gcloud`, `tsh`, `mosh`,
`docker`, `kubectl`, `exec`.

`capture_source=local` enregistre l'écran local via ffmpeg. Chaque wrapper
nécessite son client (`xfreerdp`, `ssh`, `curl`, `spicy`, `smbclient`,
`mosquitto_pub`, `redis-cli`, `psql`, `mysql`).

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

## Erreurs et réparation

Chaque erreur a un code symbolique et un statut de sortie ; le mode JSON affiche
l'enregistrement complet. `doctor` vérifie la configuration, ffmpeg et les
clients. `repair` restaure depuis `.bak` ou recrée la configuration quand
`auto_repair=true`. Les écritures utilisent un verrou, une sauvegarde horodatée
et un renommage atomique.

## Licences

Le code Rust est original et n'utilise que la bibliothèque standard. Les clients
externes et ffmpeg sont lancés comme processus séparés, jamais liés. Le ffmpeg
Homebrew (GPL-3) sert uniquement d'outil. Le code MPL-2.0 a été évité. Les
traductions de l'interface sont des données dans le fichier source.

## Tests

```
./autoremotelogin selftest
```

L'auto-test vérifie MD5, AES-128, DES, l'exponentiation modulaire, de grands
vecteurs DH et l'analyse de la configuration. Des serveurs RFB simulés couvrent
la connexion ARD, VNC Auth, l'enregistrement, l'arrêt sur écran statique, la
boucle du service, le rechargement à chaud, l'authentification web, les
traductions, le rafraîchissement complet, le changement de taille, le JPEG en
direct, la saisie distante et la modification de la configuration.

## Traduction

Le fichier canonique est `README.md`. Les traductions sont à la racine sous
`README.<code>.md` et suivent le même ordre de sections. Les chaînes de
l'interface sont dans `I18N_JSON` au format JSON dans `autoremotelogin.rs` ; une
nouvelle langue s'ajoute là et dans `UI_LANGS`. Les commandes, clés de
configuration et blocs de code restent en anglais dans toutes les traductions.
