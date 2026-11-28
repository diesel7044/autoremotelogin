# autoremotelogin

[English](README.md) | [Русский](README.ru.md) | [Deutsch](README.de.md) | [Español](README.es.md) | [Français](README.fr.md) | 简体中文

版本 3.0.0。单文件 Rust 服务：打开远程会话并保持连接、录制屏幕，提供功能完整的多语言 Web 界面。

## 用途

macOS 只允许一个用户进行系统自动登录。本工具可通过多种协议登录任意数量的主机和账户，随后断开连接但不结束会话。守护进程持续 ping 主机、计划登录、热加载配置，并把屏幕以带远程控制的方式推到浏览器。

## 特性

- 单个 Rust 源文件，仅用标准库，无需 Cargo 工程。
- 在 macOS 与 Linux 上用 `rustc --edition 2021 -O` 编译。
- 原生 RFB/VNC 客户端：ARD type 30、经典 VNC Auth（DES）和 None。
- 增量矩形更新、持久帧缓冲、周期性全量刷新，并处理屏幕尺寸变化（DesktopSize / ExtendedDesktopSize）。
- 40 多种协议名：原生 VNC 加上 SSH、RDP、SPICE、HTTP、FTP、SMTP、IMAP、POP3、LDAP、SNMP、SMB、MQTT、Redis、数据库、命令行工具和本地录屏的封装。
- ping 成功后登录，延迟、抖动、重试和隔离均可配置。
- 登录成功后自动回写配置：IP、主机名、Tailscale IP、公网 IP、端口和默认值。
- 原子写入配置、带时间戳的 `.bak` 备份、恢复、锁文件和 `--dry-run`。
- 按可配置间隔热加载配置。
- 通过 ffmpeg 录制：硬件加速探测、时间与大小限制、可用空间百分比、磁盘检查、静态画面停止和保留期清理。
- Web 界面监听 47891 端口，默认绑定 `0.0.0.0` 并由令牌保护：仪表盘、主机管理、配置编辑器、实时 MJPEG 画面、鼠标键盘输入、截图、录像、日志，共六种界面语言。
- 结构化错误码、JSON 输出，以及 `doctor`、`repair`、`selftest` 命令。

## 安装

一条命令，无需克隆仓库：

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.rs \
  | rustc --edition 2021 -O - -o /usr/local/bin/autoremotelogin
```

带注释的配置模板：

```
curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.conf.txt \
  -o autoremotelogin.conf.txt
```

模板是可选的：若配置文件和备份都不存在，程序会用内嵌模板自行创建，权限为 `0600`。

验证构建：

```
autoremotelogin selftest
autoremotelogin --config autoremotelogin.conf.txt validate
```

## 快速开始

```
autoremotelogin help
autoremotelogin --config autoremotelogin.conf.txt host list
autoremotelogin --config autoremotelogin.conf.txt ping mac-build-01
autoremotelogin --config autoremotelogin.conf.txt login mac-build-01
autoremotelogin --config autoremotelogin.conf.txt --progress capture start mac-build-01
autoremotelogin --config autoremotelogin.conf.txt service install
autoremotelogin --config autoremotelogin.conf.txt service start
```

## 访问 Web 界面

界面默认监听所有网络接口：`http://HOST:47891/`。它**并非**无保护开放：`web_auth=true` 要求访问令牌。

- 首次启动时生成随机令牌，写入配置的 `web_token`，只打印一次到标准输出，不写入日志文件。
- 在登录页输入令牌；浏览器会获得 `HttpOnly`、`SameSite=Strict` 的 cookie。脚本可使用 `Authorization: Bearer TOKEN`；MJPEG 的 `<img>` 使用 cookie。令牌不会出现在 URL 中。
- 自定义令牌：`autoremotelogin config set web_token VALUE`，或编辑 `[defaults]` 中的 `web_token`。请使用字母数字字符。
- 只想监听本机：设置 `web_bind = 127.0.0.1`。
- 若要暴露到可信网络之外，请在前方部署 TLS 反向代理。绑定到 `0.0.0.0` 时不要关闭 `web_auth`。
- `web_language` 设置默认语言（`en`、`ru`、`de`、`es`、`fr`、`zh`）；访问者可随时在页头切换。

## 截图

使用模拟 VNC 主机和示例数据拍摄。

![带实时 VNC 画面的仪表盘](docs/screenshots/web-dashboard.png)

![俄语界面仪表盘](docs/screenshots/web-dashboard-ru.png)

![配置编辑器与日志](docs/screenshots/web-config-editor.png)

## Web 端点

| 端点 | 用途 |
| --- | --- |
| `GET /` | 仪表盘：主机、画面、输入、配置、文件、日志 |
| `GET /login` | 登录页 |
| `POST /api/login` | 用令牌换取会话 cookie（请求体：`token=`） |
| `POST /api/logout` | 清除 cookie |
| `GET /stream?host=` | 实时 MJPEG 流，`web_fps` 为 24–60 |
| `GET /shot?host=` | 从当前会话取一张 JPEG |
| `GET /file?path=` | 提供已保存的截图或视频 |
| `GET /api/status` | 版本、运行时间、主机数、会话数、错误 |
| `GET /api/hosts` | JSON 格式的有效主机列表 |
| `GET /api/protocols` | 所有协议名 |
| `GET /api/specs` | 全部 121 项设置及说明 |
| `GET /api/i18n` | 内嵌界面翻译 |
| `GET /api/config/get?host=&key=` | 读取某项有效值 |
| `GET /api/config/set?host=&key=&value=` | 原子写入一个配置项 |
| `GET /api/config/diff` | 与默认值的差异 |
| `GET /api/reload` | 立即重新加载配置 |
| `GET /api/host/add?host=` | 添加主机段 |
| `GET /api/host/remove?host=` | 删除主机段 |
| `GET /api/ping?host=` | 启动 ping |
| `GET /api/login?host=` | 启动登录任务 |
| `GET /api/capture?host=` | 启动录制任务 |
| `GET /api/screenshot?host=` | 保存 JPEG 截图 |
| `GET /api/discover?host=` | 发现 DNS、Tailscale 和公网 IP |
| `POST /api/autologin` | 添加主机并登录；`pass` 放在请求体中 |
| `GET /api/click?host=&x=&y=&button=1` | 发送 VNC 指针事件 |
| `GET /api/key?host=&text=abc` | 发送按键 |
| `GET /api/files?kind=screenshot` | 列出 JPEG 文件 |
| `GET /api/files?kind=video` | 列出 MP4 文件 |
| `GET /api/logs?lines=80` | 查看日志末尾 |
| `GET /api/errors` | 错误码目录 |

除 `/login` 和 `/api/login` 外，所有端点都需要认证。

实时画面是真正的 MJPEG 流：每台主机一个长期存活的 ffmpeg 进程，把 JPEG 帧送入 multipart 响应。浏览器直接渲染 `/stream?host=...`，不使用轮询定时器。`web_fps` 默认 24，可调至 60；`capture_fps` 对 MP4 录制同样适用。VNC 使用增量矩形和持久帧缓冲，每 `vnc_full_refresh_seconds`（默认 30）请求一次全量刷新，并在远端屏幕尺寸变化时重建帧缓冲并重启编码器。未变化的帧不会重新编码。点击图片发送指针事件，文本框发送按键，都进入同一个 VNC 会话。`/shot` 仍用于保存单张 JPEG 截图。

## 配置

配置为 UTF-8 文本文件，键和值使用 ASCII。`[defaults]` 包含所有变量及其默认值，`[host "name"]` 段只覆盖不同之处。

```
[defaults]
protocol = vnc
auth_type = ard30
web_enabled = true
web_bind = 0.0.0.0
web_port = 47891
web_auth = true
web_token = replace-with-your-token
web_language = zh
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

模板中的所有地址均为 RFC 5737 文档示例值。

重要变量：`protocol`、`auth_type`、`host`、`hostname`、`port`、`username`、`password`；用于文件外密钥的 `password_env`、`password_file`、`ssh_key_path`；`ping_*`、`login_delay`、`jitter`、`disconnect_delay`、`retries`；`config_*`、`capture_*`、`rdp_*`；以及 `web_enabled`、`web_bind`、`web_port`、`web_auth`、`web_token`、`web_language`、`web_fps`、`vnc_full_refresh_seconds`。

- `active_hours`、`timezone`、`notify_webhook`、`config_auto_write`、`enable_autoconfig`、`max_parallel` 用于限制或上报任务活动。

运行 `autoremotelogin help` 可查看全部 121 个变量及说明。

## 命令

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

全局参数：`--config PATH`、`--dry-run`、`--progress`、`--json`、`--verbose`、`--quiet`。

## 协议

原生：`vnc`、`ard`、`rfb`、`proxmox`、`vmware`，支持 ARD type 30、VNC Auth（type 2）或 None。

封装：`ssh`、`sftp`、`scp`、`x11`、`rdp`、`xrdp`、`smb`、`spice`、`http`、`https`、`redfish`、`ipmi`、`ldap`、`ldaps`、`ftp`、`ftps`、`smtp`、`smtps`、`imap`、`imaps`、`pop3`、`pop3s`、`webdav`、`winrm`、`snmp`、`telnet`、`serial`、`mqtt`、`redis`、`postgres`、`mysql`、`nx`、`ssm`、`gcloud`、`tsh`、`mosh`、`docker`、`kubectl`、`exec`。

`capture_source=local` 通过 ffmpeg 录制本机屏幕。每个封装都需要对应客户端（`xfreerdp`、`ssh`、`curl`、`spicy`、`smbclient`、`mosquitto_pub`、`redis-cli`、`psql`、`mysql`）。

## 架构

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

## 错误与修复

每个错误都有符号码和退出状态；JSON 模式输出完整记录。`doctor` 检查配置、ffmpeg 和客户端。`repair` 从 `.bak` 恢复配置，或在 `auto_repair=true` 时按模板重建。写入使用锁文件、带时间戳的备份和原子重命名。

## 许可说明

Rust 源码为原创，仅使用标准库。外部客户端和 ffmpeg 作为独立进程启动，从不链接进二进制文件。Homebrew 的 ffmpeg（GPL-3）仅作为工具使用。刻意避免了 MPL-2.0 代码。界面翻译是源文件中的数据，而非第三方代码。

## 测试

```
./autoremotelogin selftest
```

自检验证 MD5、AES-128、DES、模幂运算、大整数 DH 向量和配置解析。开发环境中的模拟 RFB 服务器覆盖 ARD 登录、VNC Auth、录制、静态画面停止、服务循环、热加载、Web 认证、翻译、全量刷新、尺寸变化、实时 JPEG、远程输入和配置修改。

## 翻译

规范文件为 `README.md`。各语言文件位于仓库根目录，命名为 `README.<代码>.md`，章节顺序一致。界面字符串在 `autoremotelogin.rs` 的 `I18N_JSON` 中以 JSON 保存；新增语言需在此处和 `UI_LANGS` 中添加。所有译本中的命令、配置键和代码块保持英文。
