# autoremotelogin

[English](README.md) | Русский | [Deutsch](README.de.md) | [Español](README.es.md) | [Français](README.fr.md) | [简体中文](README.zh-CN.md)

Версия 3.0.0. Однофайловая служба на Rust: открывает удалённые сессии, держит
их открытыми, записывает экран и предоставляет полноценный многоязычный веб-интерфейс.

## Зачем

macOS разрешает системный автовход только для одного пользователя. Эта программа
входит на любое число хостов и под разных пользователей по множеству протоколов,
затем отключается, не завершая сессию. Служба пингует хосты, планирует входы,
перечитывает конфиг без перезапуска и передаёт экран в браузер с удалённым управлением.

## Возможности

- Один исходный файл Rust, только стандартная библиотека, без Cargo-проекта.
- Сборка на macOS и Linux командой `rustc --edition 2021 -O`.
- Собственный клиент RFB/VNC: ARD type 30, классический VNC Auth (DES) и None.
- Инкрементальные прямоугольники, постоянный буфер кадра, периодический полный
  рефреш и обработка изменения размера экрана (DesktopSize / ExtendedDesktopSize).
- Более 40 имён протоколов: VNC и обёртки для SSH, RDP, SPICE, HTTP, FTP, SMTP,
  IMAP, POP3, LDAP, SNMP, SMB, MQTT, Redis, баз данных, CLI и локальной записи экрана.
- Вход после пинга с настраиваемыми задержкой, джиттером, повторами и карантином.
- Самозапись конфига после удачного входа: IP, hostname, Tailscale IP, внешний IP,
  порты и значения по умолчанию.
- Атомарная запись конфига, бекапы `.bak` с таймштампом, восстановление, лок,
  режим `--dry-run`.
- Горячая перезагрузка конфига с настраиваемым интервалом.
- Запись через ffmpeg с определением аппаратного ускорения, лимитами времени и
  размера, процентом свободного места, проверками диска, остановкой на статичном
  кадре и очисткой старых файлов.
- Веб-интерфейс на порту 47891, по умолчанию слушает `0.0.0.0` и защищён токеном:
  панель, управление хостами, редактор конфига, живой MJPEG-экран, мышь и клавиатура,
  скриншоты, видео, логи, шесть языков интерфейса.
- Структурированные коды ошибок, JSON-вывод, команды doctor, repair, selftest.

## Установка

Одной командой, без клонирования репозитория:

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.rs \
  | rustc --edition 2021 -O - -o /usr/local/bin/autoremotelogin
```

Шаблон конфига с комментариями:

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.conf.txt \
  -o autoremotelogin.conf.txt
```

Шаг с шаблоном необязателен: если файла нет и бекапа нет, программа создаёт
конфиг сама из встроенного шаблона с правами `0600`.

Проверка сборки:

```
autoremotelogin selftest
autoremotelogin --config autoremotelogin.conf.txt validate
```

## Быстрый старт

```
autoremotelogin help
autoremotelogin --config autoremotelogin.conf.txt host list
autoremotelogin --config autoremotelogin.conf.txt ping mac-build-01
autoremotelogin --config autoremotelogin.conf.txt login mac-build-01
autoremotelogin --config autoremotelogin.conf.txt --progress capture start mac-build-01
autoremotelogin --config autoremotelogin.conf.txt service install
autoremotelogin --config autoremotelogin.conf.txt service start
```

## Доступ к веб-интерфейсу

Интерфейс по умолчанию слушает все интерфейсы: `http://HOST:47891/`. Он **не**
открыт для всех: при `web_auth=true` требуется токен доступа.

- При первом запуске генерируется случайный токен (48 символов), который
  записывается в конфиг как `web_token`, печатается один раз в stdout и не пишется в лог.
- Введите токен на экране входа; браузер получит cookie с флагами `HttpOnly` и
  `SameSite=Strict`. Для скриптов работает `Authorization: Bearer TOKEN`; `<img>` потока
  использует cookie. Токен не передаётся в URL.
- Свой токен: `autoremotelogin config set web_token VALUE` или правка `web_token`
  в секции `[defaults]`. Используйте только буквы и цифры.
- Чтобы слушать только локальный адрес, установите `web_bind = 127.0.0.1`.
- Для доступа вне доверенной сети поставьте TLS-прокси спереди. Не отключайте
  `web_auth` при привязке к `0.0.0.0`.
- `web_language` задаёт язык по умолчанию (`en`, `ru`, `de`, `es`, `fr`, `zh`);
  переключатель находится в шапке интерфейса.

## Скриншоты

Снято на mock VNC-хосте с демонстрационными данными.

![Панель с живым VNC-потоком](docs/screenshots/web-dashboard.png)

![Панель на русском](docs/screenshots/web-dashboard-ru.png)

![Редактор конфига и логи](docs/screenshots/web-config-editor.png)

## Эндпоинты веб-интерфейса

| Эндпоинт | Назначение |
| --- | --- |
| `GET /` | Панель: хосты, экран, ввод, конфиг, файлы, логи |
| `GET /login` | Страница входа |
| `POST /api/login` | Обмен токена на cookie (тело: `token=`) |
| `POST /api/logout` | Сброс cookie |
| `GET /stream?host=` | Живой MJPEG-поток, `web_fps` от 24 до 60 |
| `GET /shot?host=` | Один JPEG из живой сессии |
| `GET /file?path=` | Выдача сохранённого скриншота или видео |
| `GET /api/status` | Версия, время работы, хосты, сессии, ошибки |
| `GET /api/hosts` | Список хостов в JSON |
| `GET /api/protocols` | Все имена протоколов |
| `GET /api/specs` | Все 121 настроек с описаниями |
| `GET /api/i18n` | Встроенные переводы интерфейса |
| `GET /api/config/get?host=&key=` | Прочитать действующее значение |
| `GET /api/config/set?host=&key=&value=` | Записать ключ конфига атомарно |
| `GET /api/config/diff` | Отклонения от дефолтов |
| `GET /api/reload` | Немедленно перечитать конфиг |
| `GET /api/host/add?host=` | Добавить секцию хоста |
| `GET /api/host/remove?host=` | Удалить секцию хоста |
| `GET /api/ping?host=` | Запустить пинг |
| `GET /api/login?host=` | Запустить задачу входа |
| `GET /api/capture?host=` | Запустить запись |
| `GET /api/screenshot?host=` | Сохранить скриншот |
| `GET /api/discover?host=` | Поиск DNS, Tailscale и внешнего IP |
| `POST /api/autologin` | Добавить хост и войти; `pass` передаётся в теле |
| `GET /api/click?host=&x=&y=&button=1` | Событие указателя VNC |
| `GET /api/key?host=&text=abc` | Отправить клавиши |
| `GET /api/files?kind=screenshot` | Список JPEG |
| `GET /api/files?kind=video` | Список MP4 |
| `GET /api/logs?lines=80` | Хвост лога |
| `GET /api/errors` | Справочник кодов ошибок |

Все эндпоинты, кроме `/login` и `/api/login`, требуют авторизации.

Живой экран — настоящий MJPEG-поток: один долгоживущий ffmpeg на хост отдаёт
JPEG-кадры в multipart-ответ. Браузер отображает `/stream?host=...` напрямую, без
таймера опроса. `web_fps` по умолчанию 24, можно поднять до 60; `capture_fps` —
аналогично для MP4. VNC использует инкрементальные прямоугольники и постоянный
буфер кадра, запрашивает полный рефреш каждые `vnc_full_refresh_seconds` (30 по
умолчанию) и пересоздаёт буфер и кодировщик при смене размера удалённого экрана.
Неизменившиеся кадры не перекодируются. Клик по картинке отправляет указатель,
поле ввода — клавиши в ту же сессию VNC. `/shot` остаётся для одиночного скриншота.

## Конфигурация

Конфиг — обычный текстовый файл UTF-8 с ASCII-ключами и значениями. Секция
`[defaults]` содержит все переменные со значениями по умолчанию. Секции
`[host "name"]` переопределяют только отличия.

```
[defaults]
protocol = vnc
auth_type = ard30
ping_interval = 60
login_delay = 60
web_enabled = true
web_bind = 0.0.0.0
web_port = 47891
web_auth = true
web_token = replace-with-your-token
web_language = ru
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

Все адреса в поставляемом шаблоне — документальные значения RFC 5737.

Важные переменные: `protocol`, `auth_type`, `host`, `hostname`, `port`,
`username`, `password`; `password_env`, `password_file`, `ssh_key_path` для
секретов вне файла; `ping_*`, `login_delay`, `jitter`, `disconnect_delay`,
`retries`, `retry_backoff`; `config_*` для перезагрузки и самозаписи;
`capture_*` для записи; `web_enabled`, `web_bind`, `web_port`, `web_auth`,
`web_token`, `web_language`, `web_fps`, `vnc_full_refresh_seconds`; `rdp_*` —
полный набор настроек xfreerdp.

- `active_hours`, `timezone`, `notify_webhook`, `config_auto_write`, `enable_autoconfig`, `max_parallel` ограничивают или сообщают об активности задач.

`autoremotelogin help` печатает все 121 переменных с описаниями.

## Команды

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

Глобальные флаги: `--config PATH`, `--dry-run`, `--progress`, `--json`,
`--verbose`, `--quiet`.

## Протоколы

Собственные: `vnc`, `ard`, `rfb`, `proxmox`, `vmware` с ARD type 30, VNC Auth
(type 2) или None.

Обёртки: `ssh`, `sftp`, `scp`, `x11`, `rdp`, `xrdp`, `smb`, `spice`, `http`,
`https`, `redfish`, `ipmi`, `ldap`, `ldaps`, `ftp`, `ftps`, `smtp`, `smtps`,
`imap`, `imaps`, `pop3`, `pop3s`, `webdav`, `winrm`, `snmp`, `telnet`, `serial`,
`mqtt`, `redis`, `postgres`, `mysql`, `nx`, `ssm`, `gcloud`, `tsh`, `mosh`,
`docker`, `kubectl`, `exec`.

`capture_source=local` записывает локальный экран через ffmpeg. Для обёрток нужен
соответствующий клиент (`xfreerdp`, `ssh`, `curl`, `spicy`, `smbclient`,
`mosquitto_pub`, `redis-cli`, `psql`, `mysql`); отсутствующий клиент даёт понятную
ошибку `E_PROTO_UNSUPPORTED`.

## Архитектура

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

## Ошибки и восстановление

Каждая ошибка имеет символический код и код выхода; JSON-режим печатает полную
запись. `doctor` проверяет конфиг, ffmpeg и клиентов. `repair` восстанавливает
конфиг из `.bak` или создаёт заново из шаблона при `auto_repair=true`. Запись
использует лок, бекап с таймштампом и атомарное переименование.

## Лицензии

Исходный код на Rust оригинален и использует только стандартную библиотеку.
Внешние клиенты и ffmpeg запускаются отдельными процессами и не линкуются в
бинарник. Homebrew-сборка ffmpeg (GPL-3) используется только как инструмент.
Кода под MPL-2.0 намеренно нет. Переводы интерфейса — данные в исходном файле.

## Тесты

```
./autoremotelogin selftest
```

Самотест проверяет MD5, AES-128, DES, модульное возведение в степень, большие
DH-векторы и парсинг конфига. Mock-серверы RFB в среде разработки покрывают
ARD-вход, VNC Auth, запись, остановку на статике, цикл службы, горячую
перезагрузку, авторизацию вебморды, переводы, полный рефреш, смену размера,
живой JPEG, удалённый ввод и правку конфига.

## Переводы

Канонический файл — `README.md`. Переводы лежат в корне как `README.<код>.md` и
повторяют структуру разделов. Строки интерфейса встроены в `I18N_JSON` в
`autoremotelogin.rs`; новый язык нужно добавить туда и в `UI_LANGS`. Команды,
ключи конфига и блоки кода во всех переводах остаются на английском.
