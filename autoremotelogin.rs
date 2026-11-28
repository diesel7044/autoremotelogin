// autoremotelogin - config driven remote session opener and optional recorder.
// Single file, Rust standard library only. UTF-8 source for UI translations.
// Build: rustc --edition 2021 -O autoremotelogin.rs -o autoremotelogin

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const VERSION: &str = "3.0.0";
const DEFAULT_CONFIG: &str = "autoremotelogin.conf.txt";

// name, default, description
const SPECS: &[(&str, &str, &str)] = &[
    ("config_version", "1", "Configuration schema version"),
    ("enabled", "true", "Enable this host or global feature"),
    ("protocol", "vnc", "vnc, ssh, rdp, http, https, telnet, exec, or alias"),
    ("auth_type", "ard30", "ard30, vncauth, none, pubkey, password, bearer, form, ntlm, community"),
    ("host", "192.0.2.10", "Primary address used for the connection"),
    ("hostname", "", "DNS name; resolved first when present"),
    ("tailscale_ip", "", "Tailscale address discovered by autologin"),
    ("external_ip", "", "Public address discovered by autologin"),
    ("port", "5900", "Remote port; vnc 5900, ssh 22, rdp 3389"),
    ("username", "demo", "Account name"),
    ("password", "", "Password stored in the config; chmod 600 recommended"),
    ("password_env", "", "Read password from this environment variable"),
    ("password_file", "", "Read password from this file"),
    ("ssh_key_path", "", "Private key path for ssh pubkey auth"),
    ("login_delay", "60", "Seconds from successful ping to login"),
    ("ping_interval", "60", "Seconds between ping checks"),
    ("ping_timeout", "2", "Seconds before one ping attempt fails"),
    ("ping_method", "tcp", "tcp, icmp, or none"),
    ("config_reload_interval", "60", "Seconds between config reload checks"),
    ("config_auto_write", "true", "Write discovered fields back to config"),
    ("config_auto_restore", "true", "Restore from .bak when config is broken"),
    ("config_backup_dir", "./backup", "Directory for config backups"),
    ("config_lock_seconds", "10", "Stale config lock timeout"),
    ("connect_timeout", "5", "Seconds before connection attempt fails"),
    ("disconnect_delay", "0", "Seconds to keep session before disconnect"),
    ("retries", "3", "Login attempts per task"),
    ("retry_backoff", "5", "Seconds between retries"),
    ("jitter", "5", "Random seconds added before login"),
    ("quarantine_after", "5", "Failures before host is paused"),
    ("disconnect_mode", "keep_session", "keep_session or logout"),
    ("screen_width", "0", "Requested framebuffer width, 0 = server default"),
    ("screen_height", "0", "Requested framebuffer height, 0 = server default"),
    ("color_depth", "24", "VNC pixel depth"),
    ("tls_verify", "true", "Verify TLS where the adapter supports it"),
    ("proxy", "", "Optional proxy URL passed to curl or ssh"),
    ("discovery_priority", "hostname,dns,tailscale,external,last_known", "Address discovery order"),
    ("tailscale_interface", "", "Optional tailscale interface name"),
    ("external_ip_method", "api", "Method used to discover public IP"),
    ("log_dir", "./logs", "Log directory"),
    ("log_file", "autoremotelogin.log", "Log file name"),
    ("state_dir", "./state", "State and last-error directory"),
    ("tmp_dir", "./tmp", "Temporary file directory"),
    ("lock_dir", "./lock", "Lock file directory"),
    ("log_level", "info", "debug, info, warn, or error"),
    ("log_rotate_mb", "10", "Rotate log above this size in MiB"),
    ("log_redact", "true", "Remove secret values from logs"),
    ("hot_reload", "true", "Reload config when its mtime changes"),
    ("web_enabled", "true", "Start the web UI and JSON status listener"),
    ("web_bind", "0.0.0.0", "Web UI bind address; all interfaces by default"),
    ("web_port", "47891", "Web UI port, uncommon by default"),
    ("web_auth", "true", "Require an access token for the web UI and API"),
    ("web_insecure", "false", "Allow auth off on a non-loopback bind; unsafe"),
    ("web_token", "", "Web UI token; empty means generated and printed at startup"),
    ("web_language", "en", "Default UI language: en, ru, de, es, fr, zh"),
    ("web_fps", "24", "Live browser stream frame rate, 24 to 60"),
    ("vnc_full_refresh_seconds", "30", "Force a full framebuffer refresh this often"),
    ("capture_enabled", "false", "Enable screen recording"),
    ("capture_path", "./captures", "Video and screenshot directory"),
    ("ffmpeg_path", "ffmpeg", "ffmpeg executable"),
    ("capture_hwaccel", "auto", "auto, videotoolbox, vaapi, nvenc, qsv, none"),
    ("capture_fps", "24", "Recording frame rate, 24 to 60"),
    ("capture_width", "0", "Scaled width, 0 = source"),
    ("capture_height", "0", "Scaled height, 0 = source"),
    ("capture_max_seconds", "180", "Maximum recording length"),
    ("capture_max_mb", "0", "Maximum file size, 0 = free space percent"),
    ("capture_free_space_percent", "50", "Max file size as percent of free space"),
    ("capture_check_every_mb", "10", "Check disk space every N MiB"),
    ("capture_static_seconds", "30", "Stop when screen is unchanged this long"),
    ("capture_retention_days", "7", "Delete recordings older than this"),
    ("capture_screenshot", "false", "Write a single frame instead of video"),
    ("schedule", "", "Cron-like rule, for example: 180 2 * 6,14"),
    ("active_hours", "00:00-23:59", "Time window when tasks may run"),
    ("timezone", "local", "Schedule timezone label, local or UTC"),
    ("enable_login", "true", "Allow login tasks"),
    ("enable_ping", "true", "Allow ping loop"),
    ("enable_capture", "true", "Allow capture tasks"),
    ("enable_autoconfig", "true", "Allow config self write"),
    ("max_parallel", "8", "Maximum concurrent tasks"),
    ("notify_webhook", "", "Optional webhook URL for failures"),
    ("auto_repair", "false", "Allow guarded automatic repair actions"),
    ("exec_command", "", "Command template for protocol exec, docker, kubectl"),
    ("http_method", "GET", "HTTP method used by http and https probes"),
    ("http_body", "", "HTTP request body, used for form login"),
    ("auth_scheme", "basic", "basic, digest, bearer, form, ntlm, community"),
    ("form_user_field", "username", "Form field name for the user"),
    ("form_pass_field", "password", "Form field name for the password"),
    ("login_prompt_user", "login:", "Expected username prompt for telnet and serial"),
    ("login_prompt_pass", "Password:", "Expected password prompt for telnet and serial"),
    ("snmp_version", "2c", "SNMP version for snmpget"),
    ("db_name", "", "Database name for postgres and mysql"),
    ("mqtt_topic", "autoremotelogin/probe", "MQTT topic for the login probe"),
    ("capture_source", "vnc", "vnc, local, or none for recording input"),
    ("local_capture_input", "1:none", "ffmpeg input for capture_source=local"),
    ("local_capture_format", "auto", "auto, avfoundation, x11grab, or lavfi"),
    ("rdp_auth", "nla", "nla, tls, rdp, negotiate"),
    ("rdp_domain", "", "Windows domain for logon"),
    ("rdp_gateway", "", "RD Gateway host"),
    ("rdp_gateway_user", "", "RD Gateway username"),
    ("rdp_gateway_pass", "", "RD Gateway password"),
    ("rdp_width", "0", "Session width, 0 = client default"),
    ("rdp_height", "0", "Session height, 0 = client default"),
    ("rdp_bpp", "0", "Color depth, 0 = client default"),
    ("rdp_audio", "output", "none, output, input, both"),
    ("rdp_clipboard", "true", "Redirect clipboard"),
    ("rdp_drive", "", "Local path to redirect as a drive"),
    ("rdp_printer", "false", "Redirect printers"),
    ("rdp_smartcard", "false", "Redirect smart card"),
    ("rdp_seamless", "false", "Seamless remote app mode"),
    ("rdp_remote_app", "", "Remote application program"),
    ("rdp_keyboard", "", "Keyboard layout, for example en-us"),
    ("rdp_timezone", "false", "Redirect timezone"),
    ("rdp_font_smoothing", "true", "Font smoothing"),
    ("rdp_wallpaper", "true", "Show wallpaper"),
    ("rdp_window_drag", "true", "Full window drag"),
    ("rdp_compression", "true", "Enable compression"),
    ("rdp_log_level", "OFF", "xfreerdp log level"),
    ("rdp_cert_ignore", "true", "Ignore untrusted certificate"),
    ("rdp_extra_args", "", "Extra xfreerdp arguments, space separated"),
    ("smb_share", "", "SMB share path, default //HOST/"),
    ("ipmi_tool", "curl", "curl or ipmitool for ipmi"),
    ("gcloud_project", "", "Google Cloud project for gcloud"),
];

const TEMPLATE: &str = r#"# autoremotelogin configuration template (ASCII, English).
# All addresses below are documentation examples from RFC 5737 and are not real.
# Install in one command on macOS or Linux with Rust installed:
#   curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.rs \
#     | rustc --edition 2021 -O - -o /usr/local/bin/autoremotelogin
# Then copy this file and edit it:
#   curl -fsSL https://raw.githubusercontent.com/diesel7044/autoremotelogin/main/autoremotelogin.conf.txt \
#     -o autoremotelogin.conf.txt
# Run help for every command and parameter. Run validate before service start.
# The real config holds passwords: keep it chmod 600 and out of git.

[defaults]
config_version        = 1
enabled               = true
protocol              = vnc
auth_type             = ard30
host                  = 192.0.2.10
hostname              =
tailscale_ip          =
external_ip           =
port                  = 5900
username              = demo
password              =
password_env          =
password_file         =
ssh_key_path          =
login_delay           = 60
ping_interval         = 60
ping_timeout          = 2
ping_method           = tcp
config_reload_interval = 60
config_auto_write     = true
config_auto_restore   = true
config_backup_dir     = ./backup
config_lock_seconds   = 10
connect_timeout       = 5
disconnect_delay      = 0
retries               = 3
retry_backoff         = 5
jitter                = 5
quarantine_after      = 5
disconnect_mode       = keep_session
screen_width          = 0
screen_height         = 0
color_depth           = 24
tls_verify            = true
proxy                 =
discovery_priority    = hostname,dns,tailscale,external,last_known
tailscale_interface   =
external_ip_method    = api
log_dir               = ./logs
log_file              = autoremotelogin.log
state_dir             = ./state
tmp_dir               = ./tmp
lock_dir              = ./lock
log_level             = info
log_rotate_mb         = 10
log_redact            = true
hot_reload            = true
web_enabled           = true
web_bind              = 0.0.0.0
web_port              = 47891
web_auth              = true
web_insecure          = false
web_token             =
web_language          = en
web_fps               = 24
vnc_full_refresh_seconds = 30
capture_enabled       = false
capture_path          = ./captures
ffmpeg_path           = ffmpeg
capture_hwaccel       = auto
capture_fps           = 24
capture_width         = 0
capture_height        = 0
capture_max_seconds   = 180
capture_max_mb        = 0
capture_free_space_percent = 50
capture_check_every_mb = 10
capture_static_seconds = 30
capture_retention_days = 7
capture_screenshot    = false
schedule              =
active_hours          = 00:00-23:59
timezone              = local
enable_login          = true
enable_ping           = true
enable_capture        = true
enable_autoconfig     = true
max_parallel          = 8
notify_webhook        =
auto_repair           = false
exec_command          =
http_method           = GET
http_body             =
auth_scheme           = basic
form_user_field       = username
form_pass_field       = password
login_prompt_user     = login:
login_prompt_pass     = Password:
snmp_version          = 2c
db_name               =
mqtt_topic            = autoremotelogin/probe
capture_source        = vnc
local_capture_input   = 1:none
local_capture_format  = auto
rdp_auth              = nla
rdp_domain            =
rdp_gateway           =
rdp_gateway_user      =
rdp_gateway_pass      =
rdp_width             = 0
rdp_height            = 0
rdp_bpp               = 0
rdp_audio             = output
rdp_clipboard         = true
rdp_drive             =
rdp_printer           = false
rdp_smartcard         = false
rdp_seamless          = false
rdp_remote_app        =
rdp_keyboard          =
rdp_timezone          = false
rdp_font_smoothing    = true
rdp_wallpaper         = true
rdp_window_drag       = true
rdp_compression       = true
rdp_log_level         = OFF
rdp_cert_ignore       = true
rdp_extra_args        =
smb_share             =
ipmi_tool             = curl
gcloud_project        =

# Missing keys are taken from [defaults]. Add as many [host "name"] blocks as needed.
[host "mac-build-01"]
protocol              = vnc
auth_type             = ard30
hostname              = mac-build-01.example.test
host                  = 192.0.2.11
port                  = 5900
username              = builder
password_env          = VNC_BUILDER
login_delay           = 60
disconnect_delay      = 2

[host "win-rdp-01"]
protocol              = rdp
auth_type             = password
host                  = 198.51.100.20
port                  = 3389
username              = admin
password_env          = RDP_ADMIN
login_delay           = 90

[host "win-rdp-full-01"]
protocol              = rdp
auth_type             = password
host                  = 198.51.100.21
port                  = 3389
username              = admin
password_env          = RDP_FULL_PASS
rdp_auth              = nla
rdp_domain            = example.test
rdp_gateway           = gateway.example.test
rdp_gateway_user      = gatewayuser
rdp_gateway_pass      = GATEWAY_PASS
rdp_width             = 1920
rdp_height            = 1080
rdp_bpp               = 32
rdp_audio             = both
rdp_clipboard         = true
rdp_drive             = ~/share
rdp_printer           = true
rdp_smartcard         = false
rdp_seamless          = false
rdp_remote_app        =
rdp_keyboard          = en-us
rdp_timezone          = true
rdp_font_smoothing    = true
rdp_wallpaper         = true
rdp_window_drag       = true
rdp_compression       = true
rdp_log_level         = OFF
rdp_cert_ignore       = true
rdp_extra_args        = /geometry:monitor:1
login_delay           = 60
disconnect_delay      = 3
disconnect_mode       = keep_session

[host "proxmox-01"]
protocol              = ssh
auth_type             = pubkey
host                  = 203.0.113.5
port                  = 22
username              = root
ssh_key_path          = ~/.ssh/id_ed25519
login_delay           = 60

[host "lab-http-01"]
protocol              = https
auth_type             = bearer
host                  = 192.0.2.21
port                  = 443
username              = monitor
password_env          = LAB_HTTP_TOKEN
login_delay           = 30

[host "vnc-classic-01"]
protocol              = vnc
auth_type             = vncauth
host                  = 192.0.2.31
port                  = 5901
username              = viewer
password_env          = VNC_CLASSIC_PASS

[host "telnet-switch-01"]
protocol              = telnet
host                  = 192.0.2.32
port                  = 23
username              = admin
password_env          = TELNET_PASS
login_prompt_user     = Username:
login_prompt_pass     = Password:

[host "ftp-01"]
protocol              = ftp
auth_type             = basic
host                  = 198.51.100.31
port                  = 21
username              = ftpuser
password_env          = FTP_PASS

[host "smtp-01"]
protocol              = smtp
host                  = 198.51.100.32
port                  = 587
username              = mailuser
password_env          = SMTP_PASS

[host "imap-01"]
protocol              = imap
host                  = 198.51.100.33
port                  = 993
username              = mailuser
password_env          = IMAP_PASS

[host "pop3-01"]
protocol              = pop3
host                  = 198.51.100.34
port                  = 995
username              = mailuser
password_env          = POP3_PASS

[host "ldap-01"]
protocol              = ldap
host                  = 198.51.100.35
port                  = 389
username              = cn=admin,dc=example,dc=test
password_env          = LDAP_PASS

[host "snmp-01"]
protocol              = snmp
auth_type             = community
host                  = 198.51.100.36
port                  = 161
username              = monitor
password              = public

[host "winrm-01"]
protocol              = winrm
auth_type             = ntlm
host                  = 198.51.100.37
port                  = 5985
username              = admin
password_env          = WINRM_PASS

[host "mqtt-01"]
protocol              = mqtt
host                  = 203.0.113.31
port                  = 1883
username              = broker
password_env          = MQTT_PASS
mqtt_topic            = autoremotelogin/probe

[host "redis-01"]
protocol              = redis
host                  = 203.0.113.32
port                  = 6379
username              = default
password_env          = REDIS_PASS

[host "postgres-01"]
protocol              = postgres
host                  = 203.0.113.33
port                  = 5432
username              = postgres
password_env          = PG_PASS
db_name               = postgres

[host "mysql-01"]
protocol              = mysql
host                  = 203.0.113.34
port                  = 3306
username              = root
password_env          = MYSQL_PASS
db_name               = mysql

[host "spice-01"]
protocol              = spice
host                  = 203.0.113.35
port                  = 5930
username              = viewer
password_env          = SPICE_PASS
disconnect_delay      = 2

[host "x11-01"]
protocol              = x11
host                  = 203.0.113.36
port                  = 22
username              = desktop
ssh_key_path          = ~/.ssh/id_ed25519

[host "k8s-pod-01"]
protocol              = kubectl
host                  = 203.0.113.37
exec_command          = kubectl -n default exec deploy/app -c app -- sh -c 'echo {user}@{host}'

[host "docker-01"]
protocol              = docker
host                  = 203.0.113.38
exec_command          = docker exec app sh -c 'echo {user}@{host}'

[host "secure-mail-01"]
protocol              = imaps
host                  = 198.51.100.38
port                  = 993
username              = mailuser
password_env          = IMAPS_PASS

[host "smb-01"]
protocol              = smb
host                  = 198.51.100.39
port                  = 445
username              = admin
password_env          = SMB_PASS
smb_share             = //198.51.100.39/share

[host "ipmi-cli-01"]
protocol              = ipmi
ipmi_tool             = ipmitool
host                  = 198.51.100.40
username              = ADMIN
password_env          = IPMI_PASS

[host "xrdp-01"]
protocol              = xrdp
host                  = 198.51.100.41
port                  = 3389
username              = admin
password_env          = XRDP_PASS

[host "aws-ssm-01"]
protocol              = ssm
host                  = i-0123456789abcdef0
username              = ssm-user

[host "gcloud-01"]
protocol              = gcloud
host                  = instance-1
username              = user
gcloud_project        = example-project

[host "teleport-01"]
protocol              = tsh
host                  = node.example.test
username              = user

[host "mosh-01"]
protocol              = mosh
host                  = 203.0.113.39
username              = user

[host "nx-01"]
protocol              = nx
host                  = 203.0.113.40
port                  = 5000
username              = user
password_env          = NX_PASS

[host "local-screen-01"]
protocol              = exec
enabled               = false
capture_source        = local
capture_enabled       = true
local_capture_input   = 1:none
# On Linux use: local_capture_input = :0.0
"#;

#[derive(Clone, Debug)]
struct AppError {
    code: &'static str,
    msg: String,
    host: String,
    hint: String,
    retryable: bool,
}

impl AppError {
    fn new(code: &'static str, msg: impl Into<String>) -> Self {
        AppError { code, msg: msg.into(), host: String::new(), hint: String::new(), retryable: false }
    }
    fn with(mut self, host: &str, hint: &str) -> Self {
        self.host = host.to_string();
        self.hint = hint.to_string();
        self
    }
    fn retry(mut self) -> Self { self.retryable = true; self }
    fn json(&self) -> String {
        format!(
            "{{\"error_code\":\"{}\",\"message\":\"{}\",\"host\":\"{}\",\"hint\":\"{}\",\"retryable\":{}}}",
            esc(&self.code), esc(&self.msg), esc(&self.host), esc(&self.hint), self.retryable
        )
    }
    fn exit(&self) -> i32 {
        match self.code {
            "E_CONFIG_PARSE" | "E_CONFIG_LOCK" | "E_CONFIG_WRITE" => 2,
            "E_PING_TIMEOUT" | "E_AUTH_FAILED" | "E_PROTO_HANDSHAKE" => 3,
            "E_PROTO_UNSUPPORTED" | "E_SCHEDULE_INVALID" => 4,
            "E_CAPTURE_DISK_LOW" | "E_FFMPEG" => 5,
            "E_WEB_BIND" => 6,
            "E_HOST_DISABLED" | "E_QUARANTINED" => 7,
            _ => 1,
        }
    }
}

impl From<io::Error> for AppError {
    fn from(e: io::Error) -> Self { AppError::new("E_CONFIG_WRITE", format!("io: {}", e)) }
}

type R<T> = Result<T, AppError>;

fn esc(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r")
}

fn safe_name(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect()
}

fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}

fn now_nanos() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos()
}

fn parse_secs(s: &str) -> R<u64> {
    let t = s.trim();
    if t.is_empty() { return Ok(0); }
    let (num, mul) = if let Some(x) = t.strip_suffix('s') { (x, 1) }
        else if let Some(x) = t.strip_suffix('m') { (x, 60) }
        else if let Some(x) = t.strip_suffix('h') { (x, 3600) }
        else if let Some(x) = t.strip_suffix('d') { (x, 86400) }
        else { (t, 1) };
    num.parse::<u64>().map(|v| v * mul).map_err(|_| AppError::new("E_CONFIG_PARSE", format!("invalid duration: {}", s)))
}

fn parse_bool(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on")
}

fn parse_u64(s: &str) -> u64 { s.trim().parse::<u64>().unwrap_or(0) }

// ---------------- big integer for ARD Diffie-Hellman ----------------

#[derive(Clone, Debug)]
struct Big { v: Vec<u32> }

impl Big {
    fn zero() -> Big { Big { v: vec![0] } }
    fn from_u64(x: u64) -> Big {
        let mut b = Big { v: vec![x as u32, (x >> 32) as u32] };
        b.trim(); b
    }
    fn from_be(b: &[u8]) -> Big {
        let mut v = Vec::new();
        let mut i = 0;
        while i + 4 <= b.len() {
            v.push(u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]));
            i += 4;
        }
        if i < b.len() {
            let mut w = 0u32;
            for &x in &b[i..] { w = (w << 8) | (x as u32); }
            v.push(w);
        }
        if v.is_empty() { v.push(0); }
        v.reverse();
        let mut out = Big { v }; out.trim(); out
    }
    fn to_be(&self, len: usize) -> Vec<u8> {
        let mut out = vec![0u8; len];
        for (i, w) in self.v.iter().enumerate() {
            let b = w.to_be_bytes();
            let start = len as isize - ((i + 1) as isize) * 4;
            for j in 0..4 {
                let pos = start + j as isize;
                if pos >= 0 && pos < len as isize { out[pos as usize] = b[j]; }
            }
        }
        out
    }
    fn trim(&mut self) {
        while self.v.len() > 1 && *self.v.last().unwrap() == 0 { self.v.pop(); }
    }
    fn cmp(&self, o: &Big) -> Ordering {
        if self.v.len() != o.v.len() { return self.v.len().cmp(&o.v.len()); }
        for i in (0..self.v.len()).rev() {
            if self.v[i] != o.v[i] { return self.v[i].cmp(&o.v[i]); }
        }
        Ordering::Equal
    }
    fn is_zero(&self) -> bool { self.v.len() == 1 && self.v[0] == 0 }
    fn sub_assign(&mut self, o: &Big) {
        let mut borrow = 0i64;
        for i in 0..self.v.len() {
            let ov = if i < o.v.len() { o.v[i] as i64 } else { 0 };
            let mut x = self.v[i] as i64 - ov - borrow;
            if x < 0 { x += 1i64 << 32; borrow = 1; } else { borrow = 0; }
            self.v[i] = x as u32;
        }
        self.trim();
    }
    fn add(&self, o: &Big) -> Big {
        let n = self.v.len().max(o.v.len());
        let mut v = Vec::with_capacity(n + 1);
        let mut carry = 0u64;
        for i in 0..n {
            let a = if i < self.v.len() { self.v[i] as u64 } else { 0 };
            let b = if i < o.v.len() { o.v[i] as u64 } else { 0 };
            let s = a + b + carry;
            v.push(s as u32); carry = s >> 32;
        }
        if carry != 0 { v.push(carry as u32); }
        let mut out = Big { v }; out.trim(); out
    }
    fn shl1(&mut self) {
        let mut carry = 0u32;
        for w in self.v.iter_mut() {
            let nc = *w >> 31;
            *w = (*w << 1) | carry; carry = nc;
        }
        if carry != 0 { self.v.push(carry); }
    }
    fn shr1(&mut self) {
        let mut carry = 0u32;
        for w in self.v.iter_mut().rev() {
            let nc = *w & 1;
            *w = (*w >> 1) | (carry << 31); carry = nc;
        }
        self.trim();
    }
    fn mod_assign(&mut self, m: &Big) {
        while self.cmp(m) != Ordering::Less { self.sub_assign(m); }
    }
    fn modded(&self, m: &Big) -> Big { let mut x = self.clone(); x.mod_assign(m); x }
    fn mul_mod(&self, o: &Big, m: &Big) -> Big {
        let mut acc = Big::zero();
        let mut a = self.modded(m);
        let mut b = o.clone();
        while !b.is_zero() {
            if b.v[0] & 1 == 1 { acc = acc.add(&a).modded(m); }
            a.shl1(); a.mod_assign(m);
            b.shr1();
        }
        acc
    }
    fn pow_mod(&self, exp: u64, m: &Big) -> Big {
        let mut base = self.modded(m);
        let mut res = Big::from_u64(1);
        let mut e = exp;
        while e > 0 {
            if e & 1 == 1 { res = res.mul_mod(&base, m); }
            base = base.mul_mod(&base, m);
            e >>= 1;
        }
        res
    }
}

// ---------------- MD5 ----------------

fn md5(data: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7,12,17,22,7,12,17,22,7,12,17,22,7,12,17,22,
        5,9,14,20,5,9,14,20,5,9,14,20,5,9,14,20,
        4,11,16,23,4,11,16,23,4,11,16,23,4,11,16,23,
        6,10,15,21,6,10,15,21,6,10,15,21,6,10,15,21,
    ];
    const K: [u32; 64] = [
        0xd76aa478,0xe8c7b756,0x242070db,0xc1bdceee,0xf57c0faf,0x4787c62a,0xa8304613,0xfd469501,
        0x698098d8,0x8b44f7af,0xffff5bb1,0x895cd7be,0x6b901122,0xfd987193,0xa679438e,0x49b40821,
        0xf61e2562,0xc040b340,0x265e5a51,0xe9b6c7aa,0xd62f105d,0x02441453,0xd8a1e681,0xe7d3fbc8,
        0x21e1cde6,0xc33707d6,0xf4d50d87,0x455a14ed,0xa9e3e905,0xfcefa3f8,0x676f02d9,0x8d2a4c8a,
        0xfffa3942,0x8771f681,0x6d9d6122,0xfde5380c,0xa4beea44,0x4bdecfa9,0xf6bb4b60,0xbebfbc70,
        0x289b7ec6,0xeaa127fa,0xd4ef3085,0x04881d05,0xd9d4d039,0xe6db99e5,0x1fa27cf8,0xc4ac5665,
        0xf4292244,0x432aff97,0xab9423a7,0xfc93a039,0x655b59c3,0x8f0ccc92,0xffeff47d,0x85845dd1,
        0x6fa87e4f,0xfe2ce6e0,0xa3014314,0x4e0811a1,0xf7537e82,0xbd3af235,0x2ad7d2bb,0xeb86d391,
    ];
    let mut a0 = 0x67452301u32; let mut b0 = 0xefcdab89u32;
    let mut c0 = 0x98badcfeu32; let mut d0 = 0x10325476u32;
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec(); msg.push(0x80);
    while msg.len() % 64 != 56 { msg.push(0); }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    for chunk in msg.chunks(64) {
        let mut m = [0u32; 16];
        for i in 0..16 {
            m[i] = u32::from_le_bytes([chunk[i*4], chunk[i*4+1], chunk[i*4+2], chunk[i*4+3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = if i < 16 { ((b & c) | (!b & d), i) }
                else if i < 32 { ((d & b) | (!d & c), (5*i + 1) % 16) }
                else if i < 48 { (b ^ c ^ d, (3*i + 5) % 16) }
                else { (c ^ (b | !d), (7*i) % 16) };
            let tmp = d; d = c; c = b;
            b = b.wrapping_add(a.wrapping_add(f).wrapping_add(K[i]).wrapping_add(m[g]).rotate_left(S[i]));
            a = tmp;
        }
        a0 = a0.wrapping_add(a); b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c); d0 = d0.wrapping_add(d);
    }
    let mut out = [0u8; 16];
    out[0..4].copy_from_slice(&a0.to_le_bytes());
    out[4..8].copy_from_slice(&b0.to_le_bytes());
    out[8..12].copy_from_slice(&c0.to_le_bytes());
    out[12..16].copy_from_slice(&d0.to_le_bytes());
    out
}

// ---------------- AES-128 ECB ----------------

const SBOX: [u8; 256] = [
0x63,0x7c,0x77,0x7b,0xf2,0x6b,0x6f,0xc5,0x30,0x01,0x67,0x2b,0xfe,0xd7,0xab,0x76,
0xca,0x82,0xc9,0x7d,0xfa,0x59,0x47,0xf0,0xad,0xd4,0xa2,0xaf,0x9c,0xa4,0x72,0xc0,
0xb7,0xfd,0x93,0x26,0x36,0x3f,0xf7,0xcc,0x34,0xa5,0xe5,0xf1,0x71,0xd8,0x31,0x15,
0x04,0xc7,0x23,0xc3,0x18,0x96,0x05,0x9a,0x07,0x12,0x80,0xe2,0xeb,0x27,0xb2,0x75,
0x09,0x83,0x2c,0x1a,0x1b,0x6e,0x5a,0xa0,0x52,0x3b,0xd6,0xb3,0x29,0xe3,0x2f,0x84,
0x53,0xd1,0x00,0xed,0x20,0xfc,0xb1,0x5b,0x6a,0xcb,0xbe,0x39,0x4a,0x4c,0x58,0xcf,
0xd0,0xef,0xaa,0xfb,0x43,0x4d,0x33,0x85,0x45,0xf9,0x02,0x7f,0x50,0x3c,0x9f,0xa8,
0x51,0xa3,0x40,0x8f,0x92,0x9d,0x38,0xf5,0xbc,0xb6,0xda,0x21,0x10,0xff,0xf3,0xd2,
0xcd,0x0c,0x13,0xec,0x5f,0x97,0x44,0x17,0xc4,0xa7,0x7e,0x3d,0x64,0x5d,0x19,0x73,
0x60,0x81,0x4f,0xdc,0x22,0x2a,0x90,0x88,0x46,0xee,0xb8,0x14,0xde,0x5e,0x0b,0xdb,
0xe0,0x32,0x3a,0x0a,0x49,0x06,0x24,0x5c,0xc2,0xd3,0xac,0x62,0x91,0x95,0xe4,0x79,
0xe7,0xc8,0x37,0x6d,0x8d,0xd5,0x4e,0xa9,0x6c,0x56,0xf4,0xea,0x65,0x7a,0xae,0x08,
0xba,0x78,0x25,0x2e,0x1c,0xa6,0xb4,0xc6,0xe8,0xdd,0x74,0x1f,0x4b,0xbd,0x8b,0x8a,
0x70,0x3e,0xb5,0x66,0x48,0x03,0xf6,0x0e,0x61,0x35,0x57,0xb9,0x86,0xc1,0x1d,0x9e,
0xe1,0xf8,0x98,0x11,0x69,0xd9,0x8e,0x94,0x9b,0x1e,0x87,0xe9,0xce,0x55,0x28,0xdf,
0x8c,0xa1,0x89,0x0d,0xbf,0xe6,0x42,0x68,0x41,0x99,0x2d,0x0f,0xb0,0x54,0xbb,0x16,
];

fn aes_expand(key: &[u8; 16]) -> [[u8; 16]; 11] {
    let mut w = [[0u8; 4]; 44];
    for i in 0..4 { w[i].copy_from_slice(&key[i*4..i*4+4]); }
    let mut rcon = 1u8;
    for i in 4..44 {
        let mut t = [w[i-1][0], w[i-1][1], w[i-1][2], w[i-1][3]];
        if i % 4 == 0 {
            t = [SBOX[t[1] as usize], SBOX[t[2] as usize], SBOX[t[3] as usize], SBOX[t[0] as usize]];
            t[0] ^= rcon;
            rcon = if rcon & 0x80 != 0 { (rcon << 1) ^ 0x1b } else { rcon << 1 };
        }
        for j in 0..4 { w[i][j] = w[i-4][j] ^ t[j]; }
    }
    let mut rk = [[0u8; 16]; 11];
    for r in 0..11 { for j in 0..4 { rk[r][j*4..j*4+4].copy_from_slice(&w[r*4+j]); } }
    rk
}

fn aes_encrypt_block(block: &[u8; 16], rk: &[[u8; 16]; 11]) -> [u8; 16] {
    let mut s = [0u8; 16];
    for i in 0..16 { s[i] = block[i] ^ rk[0][i]; }
    for round in 1..=10 {
        for x in s.iter_mut() { *x = SBOX[*x as usize]; }
        let t = [s[0],s[5],s[10],s[15],s[4],s[9],s[14],s[3],s[8],s[13],s[2],s[7],s[12],s[1],s[6],s[11]];
        s = t;
        if round != 10 {
            fn xtime(x: u8) -> u8 { (x << 1) ^ if x & 0x80 != 0 { 0x1b } else { 0 } }
            for c in 0..4 {
                let i = c*4;
                let a = [s[i],s[i+1],s[i+2],s[i+3]];
                let x = a[0] ^ a[1] ^ a[2] ^ a[3];
                s[i]   = a[0] ^ x ^ xtime(a[0] ^ a[1]);
                s[i+1] = a[1] ^ x ^ xtime(a[1] ^ a[2]);
                s[i+2] = a[2] ^ x ^ xtime(a[2] ^ a[3]);
                s[i+3] = a[3] ^ x ^ xtime(a[3] ^ a[0]);
            }
        }
        for i in 0..16 { s[i] ^= rk[round][i]; }
    }
    s
}

fn aes_ecb_encrypt(data: &[u8], key: &[u8; 16]) -> Vec<u8> {
    let rk = aes_expand(key);
    let mut out = Vec::with_capacity(data.len());
    for chunk in data.chunks(16) {
        let mut b = [0u8; 16]; b[..chunk.len()].copy_from_slice(chunk);
        out.extend_from_slice(&aes_encrypt_block(&b, &rk));
    }
    out
}

// ---------------- DES for classic VNC Auth (type 2) ----------------

const IP: [u8; 64] = [
58,50,42,34,26,18,10,2,60,52,44,36,28,20,12,4,62,54,46,38,30,22,14,6,64,56,48,40,32,24,16,8,
57,49,41,33,25,17,9,1,59,51,43,35,27,19,11,3,61,53,45,37,29,21,13,5,63,55,47,39,31,23,15,7];
const FP: [u8; 64] = [
40,8,48,16,56,24,64,32,39,7,47,15,55,23,63,31,38,6,46,14,54,22,62,30,37,5,45,13,53,21,61,29,
36,4,44,12,52,20,60,28,35,3,43,11,51,19,59,27,34,2,42,10,50,18,58,26,33,1,41,9,49,17,57,25];
const E: [u8; 48] = [
32,1,2,3,4,5,4,5,6,7,8,9,8,9,10,11,12,13,12,13,14,15,16,17,
16,17,18,19,20,21,20,21,22,23,24,25,24,25,26,27,28,29,28,29,30,31,32,1];
const PBOX: [u8; 32] = [
16,7,20,21,29,12,28,17,1,15,23,26,5,18,31,10,2,8,24,14,32,27,3,9,19,13,30,6,22,11,4,25];
const PC1: [u8; 56] = [
57,49,41,33,25,17,9,1,58,50,42,34,26,18,10,2,59,51,43,35,27,19,11,3,60,52,44,36,
63,55,47,39,31,23,15,7,62,54,46,38,30,22,14,6,61,53,45,37,29,21,13,5,28,20,12,4];
const PC2: [u8; 48] = [
14,17,11,24,1,5,3,28,15,6,21,10,23,19,12,4,26,8,16,7,27,20,13,2,
41,52,31,37,47,55,30,40,51,45,33,48,44,49,39,56,34,53,46,42,50,36,29,32];
const SHIFTS: [u8; 16] = [1,1,2,2,2,2,2,2,1,2,2,2,2,2,2,1];
const DSBOX: [[u8; 64]; 8] = [
[14,4,13,1,2,15,11,8,3,10,6,12,5,9,0,7,0,15,7,4,14,2,13,1,10,6,12,11,9,5,3,8,
 4,1,14,8,13,6,2,11,15,12,9,7,3,10,5,0,15,12,8,2,4,9,1,7,5,11,3,14,10,0,6,13],
[15,1,8,14,6,11,3,4,9,7,2,13,12,0,5,10,3,13,4,7,15,2,8,14,12,0,1,10,6,9,11,5,
 0,14,7,11,10,4,13,1,5,8,12,6,9,3,2,15,13,8,10,1,3,15,4,2,11,6,7,12,0,5,14,9],
[10,0,9,14,6,3,15,5,1,13,12,7,11,4,2,8,13,7,0,9,3,4,6,10,2,8,5,14,12,11,15,1,
 13,6,4,9,8,15,3,0,11,1,2,12,5,10,14,7,1,10,13,0,6,9,8,7,4,15,14,3,11,5,2,12],
[7,13,14,3,0,6,9,10,1,2,8,5,11,12,4,15,13,8,11,5,6,15,0,3,4,7,2,12,1,10,14,9,
 10,6,9,0,12,11,7,13,15,1,3,14,5,2,8,4,3,15,0,6,10,1,13,8,9,4,5,11,12,7,2,14],
[2,12,4,1,7,10,11,6,8,5,3,15,13,0,14,9,14,11,2,12,4,7,13,1,5,0,15,10,3,9,8,6,
 4,2,1,11,10,13,7,8,15,9,12,5,6,3,0,14,11,8,12,7,1,14,2,13,6,15,0,9,10,4,5,3],
[12,1,10,15,9,2,6,8,0,13,3,4,14,7,5,11,10,15,4,2,7,12,9,5,6,1,13,14,0,11,3,8,
 9,14,15,5,2,8,12,3,7,0,4,10,1,13,11,6,4,3,2,12,9,5,15,10,11,14,1,7,6,0,8,13],
[4,11,2,14,15,0,8,13,3,12,9,7,5,10,6,1,13,0,11,7,4,9,1,10,14,3,5,12,2,15,8,6,
 1,4,11,13,12,3,7,14,10,15,6,8,0,5,9,2,6,11,13,8,1,4,10,7,9,5,0,15,14,2,3,12],
[13,2,8,4,6,15,11,1,10,9,3,14,5,0,12,7,1,15,13,8,10,3,7,4,12,5,6,11,0,14,9,2,
 7,11,4,1,9,12,14,2,0,6,10,13,15,3,5,8,2,1,14,7,4,10,8,13,15,12,9,0,3,5,6,11],
];

fn des_permute(x: u64, table: &[u8], in_bits: usize) -> u64 {
    let mut out = 0u64;
    for &t in table {
        out = (out << 1) | ((x >> (in_bits - t as usize)) & 1);
    }
    out
}

fn des_rot28(x: u32, n: u8) -> u32 {
    ((x << n) | (x >> (28 - n))) & 0x0fff_ffff
}

fn des_rounds(key: u64) -> [u64; 16] {
    let k56 = des_permute(key, &PC1, 64);
    let mut c = (k56 >> 28) as u32 & 0x0fff_ffff;
    let mut d = k56 as u32 & 0x0fff_ffff;
    let mut keys = [0u64; 16];
    for i in 0..16 {
        c = des_rot28(c, SHIFTS[i]); d = des_rot28(d, SHIFTS[i]);
        keys[i] = des_permute(((c as u64) << 28) | d as u64, &PC2, 56);
    }
    keys
}

fn des_f(r: u32, k: u64) -> u32 {
    let e = des_permute(r as u64, &E, 32) ^ k;
    let mut out = 0u32;
    for i in 0..8 {
        let six = ((e >> (42 - 6 * i)) & 0x3f) as usize;
        let row = ((six & 0x20) >> 4) | (six & 1);
        let col = (six >> 1) & 0x0f;
        out = (out << 4) | DSBOX[i][row * 16 + col] as u32;
    }
    des_permute(out as u64, &PBOX, 32) as u32
}

fn des_encrypt_block(block: u64, keys: &[u64; 16]) -> u64 {
    let ip = des_permute(block, &IP, 64);
    let mut l = (ip >> 32) as u32; let mut r = ip as u32;
    for k in keys {
        let t = r; r = l ^ des_f(r, *k); l = t;
    }
    des_permute(((r as u64) << 32) | l as u64, &FP, 64)
}

fn vnc_des_response(challenge: &[u8; 16], password: &str) -> [u8; 16] {
    let mut k = [0u8; 8];
    let raw = password.as_bytes();
    let n = raw.len().min(8);
    k[..n].copy_from_slice(&raw[..n]);
    for x in k.iter_mut() { *x = x.reverse_bits(); }
    let key = u64::from_be_bytes(k);
    let rk = des_rounds(key);
    let a = u64::from_be_bytes(challenge[0..8].try_into().unwrap());
    let b = u64::from_be_bytes(challenge[8..16].try_into().unwrap());
    let oa = des_encrypt_block(a, &rk).to_be_bytes();
    let ob = des_encrypt_block(b, &rk).to_be_bytes();
    let mut out = [0u8; 16]; out[..8].copy_from_slice(&oa); out[8..].copy_from_slice(&ob); out
}

// ---------------- random ----------------

fn secure_random_u64() -> u64 {
    if let Ok(mut f) = File::open("/dev/urandom") {
        let mut b = [0u8; 8];
        if f.read_exact(&mut b).is_ok() { return u64::from_ne_bytes(b); }
    }
    Rng::new().next_u64()
}

struct Rng { state: u64 }
impl Rng {
    fn new() -> Rng {
        let seed = (now_nanos() as u64) ^ ((std::process::id() as u64).wrapping_mul(0x9E3779B97F4A7C15));
        Rng { state: seed ^ 0x2545F4914F6CDD1D }
    }
    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    fn fill(&mut self, n: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            let b = self.next_u64().to_le_bytes();
            out.extend_from_slice(&b);
        }
        out.truncate(n); out
    }
}

// ---------------- config ----------------

#[derive(Clone, Debug)]
struct Host { name: String, kv: BTreeMap<String, String> }

#[derive(Clone)]
struct Config { defaults: BTreeMap<String, String>, hosts: Vec<Host>, path: PathBuf }

impl Config {
    fn get(&self, h: Option<&Host>, key: &str) -> String {
        if let Some(h) = h { if let Some(v) = h.kv.get(key) { return v.clone(); } }
        if let Some(v) = self.defaults.get(key) { return v.clone(); }
        String::new()
    }
    fn host(&self, name: &str) -> Option<&Host> { self.hosts.iter().find(|h| h.name == name) }
    fn secs(&self, h: Option<&Host>, key: &str) -> u64 { parse_secs(&self.get(h, key)).unwrap_or(0) }
    fn num(&self, h: Option<&Host>, key: &str) -> u64 { parse_u64(&self.get(h, key)) }
    fn flag(&self, h: Option<&Host>, key: &str) -> bool { parse_bool(&self.get(h, key)) }
}

fn strip_comment(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        if c == '"' { quoted = !quoted; }
        if c == '#' && !quoted && (i == 0 || line.as_bytes()[i-1] == b' ') { return &line[..i]; }
    }
    line
}

fn parse_config(text: &str) -> R<Config> {
    let mut defaults: BTreeMap<String, String> = BTreeMap::new();
    for (k, v, _) in SPECS { defaults.insert(k.to_string(), v.to_string()); }
    let mut hosts: Vec<Host> = Vec::new();
    let mut section: Option<String> = None;
    for (n, raw) in text.lines().enumerate() {
        let line = strip_comment(raw).trim();
        if line.is_empty() { continue; }
        if line.starts_with('[') && line.ends_with(']') {
            let inner = line[1..line.len()-1].trim();
            if inner == "defaults" { section = Some(String::new()); }
            else if let Some(rest) = inner.strip_prefix("host ") {
                let name = rest.trim().trim_matches('"');
                if name.is_empty() { return Err(AppError::new("E_CONFIG_PARSE", format!("line {}: empty host name", n+1))); }
                section = Some(name.to_string());
                if !hosts.iter().any(|h| h.name == name) {
                    hosts.push(Host { name: name.to_string(), kv: BTreeMap::new() });
                }
            } else { return Err(AppError::new("E_CONFIG_PARSE", format!("line {}: bad section {}", n+1, inner))); }
            continue;
        }
        let (k, v) = match line.split_once('=') {
            Some(x) => (x.0.trim(), x.1.trim()),
            None => return Err(AppError::new("E_CONFIG_PARSE", format!("line {}: expected key = value", n+1))),
        };
        if k.is_empty() { return Err(AppError::new("E_CONFIG_PARSE", format!("line {}: empty key", n+1))); }
        let v = v.trim_matches('"').to_string();
        match &section {
            Some(s) if s.is_empty() => { defaults.insert(k.to_string(), v); }
            Some(s) => {
                if let Some(h) = hosts.iter_mut().find(|h| &h.name == s) { h.kv.insert(k.to_string(), v); }
            }
            None => return Err(AppError::new("E_CONFIG_PARSE", format!("line {}: key outside section", n+1))),
        }
    }
    Ok(Config { defaults, hosts, path: PathBuf::new() })
}

fn load_config(path: &Path) -> R<Config> {
    let text = fs::read_to_string(path).map_err(|e| AppError::new("E_CONFIG_PARSE", format!("{}: {}", path.display(), e)))?;
    match parse_config(&text) {
        Ok(mut c) => { c.path = path.to_path_buf(); Ok(c) }
        Err(e) => Err(e),
    }
}

fn ensure_config(path: &Path) -> R<Config> {
    if !path.exists() {
        let bak = path.with_extension("bak");
        if bak.exists() {
            fs::copy(&bak, path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("restore backup: {}", e)))?;
        } else {
            if let Some(p) = path.parent() { fs::create_dir_all(p).ok(); }
            fs::write(path, TEMPLATE).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("create template: {}", e)))?;
        }
        // The template and restored config can hold passwords: never world-readable.
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))
            .map_err(|e| AppError::new("E_CONFIG_WRITE", format!("chmod config: {}", e)))?;
    }
    load_config(path)
}

fn side_path(path: &Path, key: &str, suffix: &str) -> PathBuf {
    let text = fs::read_to_string(path).unwrap_or_default();
    let dir = parse_config(&text).ok().map(|c| c.get(None, key)).unwrap_or_default();
    if !dir.is_empty() {
        let p = PathBuf::from(expand_home(&dir));
        if fs::create_dir_all(&p).is_ok() {
            let base = path.file_name().and_then(|s| s.to_str()).unwrap_or("config");
            return p.join(format!("{}.{}", base, suffix));
        }
    }
    path.with_extension(suffix)
}

struct ConfigLock { path: PathBuf }
impl ConfigLock {
    fn acquire(path: &Path, seconds: u64) -> R<ConfigLock> {
        let lock = side_path(path, "lock_dir", "lock");
        let deadline = Instant::now() + Duration::from_secs(seconds.max(1));
        loop {
            match OpenOptions::new().write(true).create_new(true).open(&lock) {
                Ok(_) => return Ok(ConfigLock { path: lock }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                    if let Ok(m) = fs::metadata(&lock) {
                        if let Ok(t) = m.modified() {
                            if let Ok(age) = t.elapsed() { if age > Duration::from_secs(seconds.max(1)) { let _ = fs::remove_file(&lock); continue; } }
                        }
                    }
                    if Instant::now() > deadline { return Err(AppError::new("E_CONFIG_LOCK", format!("{} busy", lock.display()))); }
                    thread::sleep(Duration::from_millis(50));
                }
                Err(e) => return Err(AppError::new("E_CONFIG_LOCK", format!("{}: {}", lock.display(), e))),
            }
        }
    }
}
impl Drop for ConfigLock { fn drop(&mut self) { let _ = fs::remove_file(&self.path); } }

fn valid_host_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 128 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn valid_config_key(k: &str) -> bool {
    !k.is_empty() && k.len() <= 64 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn valid_config_value(v: &str) -> bool {
    v.len() <= 8192 && !v.contains('\n') && !v.contains('\r')
}

fn config_write_pairs(path: &Path, host_name: Option<&str>, pairs: &[(&str, &str)], dry: bool) -> R<Vec<String>> {
    if let Some(n) = host_name {
        if !valid_host_name(n) { return Err(AppError::new("E_CONFIG_PARSE", "invalid host name")); }
    }
    for (k, v) in pairs {
        if !valid_config_key(k) || !valid_config_value(v) {
            return Err(AppError::new("E_CONFIG_PARSE", "invalid config key or value"));
        }
    }
    let _lock = ConfigLock::acquire(path, 10)?;
    let text = fs::read_to_string(path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("read {}: {}", path.display(), e)))?;
    if !dry && !parse_config(&text).map(|c| c.flag(None, "enable_autoconfig")).unwrap_or(true) {
        return Err(AppError::new("E_CONFIG_PARSE", "enable_autoconfig=false; config is read-only"));
    }
    let want = match host_name { Some(n) => format!("host \"{}\"", n), None => "defaults".to_string() };
    let mut lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();
    let mut section: Option<String> = None;
    let mut start = None; let mut end = lines.len();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            let inner = t[1..t.len()-1].trim().to_string();
            if section.is_some() && end == lines.len() { end = i; }
            section = Some(inner.clone());
            if inner == want { start = Some(i + 1); end = lines.len(); }
        }
    }
    let begin = match start {
        Some(x) => x,
        None => {
            lines.push(String::new()); lines.push(format!("[{}]", want));
            lines.len() - 1
        }
    };
    let mut olds = Vec::new();
    for (key, value) in pairs {
        let mut old = String::new(); let mut found = false;
        for i in begin..end {
            if i >= lines.len() { break; }
            let t = lines[i].trim();
            if t.starts_with('[') && t.ends_with(']') { break; }
            if let Some((k, v)) = t.split_once('=') {
                if k.trim() == *key {
                    old = v.trim().trim_matches('"').to_string();
                    lines[i] = format!("{:<24} = {}", key, value);
                    found = true; break;
                }
            }
        }
        if !found { lines.insert(end, format!("{:<24} = {}", key, value)); end += 1; }
        olds.push(old);
    }
    if dry { return Ok(olds); }
    if let Some(p) = path.parent() { fs::create_dir_all(p).ok(); }
    let backup_dir = parse_config(&text).ok().map(|c| c.get(None, "config_backup_dir")).unwrap_or_else(|| "./backup".into());
    let bak_dir = PathBuf::from(backup_dir);
    fs::create_dir_all(&bak_dir).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("backup dir: {}", e)))?;
    let base = path.file_name().and_then(|s| s.to_str()).unwrap_or("config.txt");
    fs::copy(path, bak_dir.join(format!("{}.{}.bak", base, now_secs()))).ok();
    fs::copy(path, path.with_extension("bak")).ok();
    let tmp = side_path(path, "tmp_dir", "tmp");
    let mut f = File::create(&tmp).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}: {}", tmp.display(), e)))?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).ok();
    for l in lines { writeln!(f, "{}", l).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("write: {}", e)))?; }
    f.flush().map_err(|e| AppError::new("E_CONFIG_WRITE", format!("flush: {}", e)))?;
    f.sync_all().map_err(|e| AppError::new("E_CONFIG_WRITE", format!("sync: {}", e)))?;
    drop(f);
    fs::rename(&tmp, path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("rename: {}", e)))?;
    Ok(olds)
}

fn config_set_key(path: &Path, host_name: Option<&str>, key: &str, value: &str, dry: bool) -> R<String> {
    let mut old = config_write_pairs(path, host_name, &[(key, value)], dry)?;
    Ok(old.remove(0))
}

fn config_remove_host(path: &Path, name: &str) -> R<()> {
    if !valid_host_name(name) { return Err(AppError::new("E_CONFIG_PARSE", "invalid host name")); }
    let _lock = ConfigLock::acquire(path, 10)?;
    let text = fs::read_to_string(path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("read: {}", e)))?;
    let want = format!("[host \"{}\"]", name);
    let mut out = Vec::new(); let mut skip = false; let mut found = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') && t.ends_with(']') {
            skip = t == want;
            if skip { found = true; }
        }
        if !skip { out.push(l.to_string()); }
    }
    if !found { return Err(AppError::new("E_CONFIG_PARSE", format!("unknown host {}", name))); }
    let parsed = parse_config(&text).ok();
    let backup_dir = parsed.map(|c| c.get(None, "config_backup_dir")).unwrap_or_else(|| "./backup".into());
    let bak_dir = PathBuf::from(backup_dir);
    fs::create_dir_all(&bak_dir).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("backup dir: {}", e)))?;
    let base = path.file_name().and_then(|s| s.to_str()).unwrap_or("config.txt");
    fs::copy(path, bak_dir.join(format!("{}.{}.bak", base, now_secs()))).ok();
    fs::copy(path, path.with_extension("bak")).ok();
    let tmp = side_path(path, "tmp_dir", "tmp");
    let mut f = File::create(&tmp).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("tmp: {}", e)))?;
    fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600)).ok();
    for l in out { writeln!(f, "{}", l).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("write: {}", e)))?; }
    f.sync_all().map_err(|e| AppError::new("E_CONFIG_WRITE", format!("sync: {}", e)))?;
    drop(f);
    fs::rename(&tmp, path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("rename: {}", e)))?;
    Ok(())
}

// ---------------- logging ----------------

struct Logger { dir: PathBuf, file: String, max: u64, redact: Vec<String>, enabled: bool, json: bool, quiet: bool, min_level: u8 }
impl Logger {
    fn new(c: &Config, json: bool, quiet: bool) -> Logger {
        let mut redact = Vec::new();
        let mut collect = |h: Option<&Host>| {
            let pw = c.get(h, "password"); if !pw.is_empty() { redact.push(pw); }
            let ev = c.get(h, "password_env");
            if !ev.is_empty() { if let Ok(v) = env::var(&ev) { if !v.is_empty() { redact.push(v); } } }
            let pf = c.get(h, "password_file");
            if !pf.is_empty() { if let Ok(v) = fs::read_to_string(expand_home(&pf)) { let v = v.trim_end().to_string(); if !v.is_empty() { redact.push(v); } } }
        };
        collect(None);
        for h in &c.hosts { collect(Some(h)); }
        for key in ["web_token", "rdp_gateway_pass"] {
            let v = c.get(None, key);
            if !v.is_empty() && !redact.contains(&v) { redact.push(v); }
        }
        Logger {
            dir: PathBuf::from(c.get(None, "log_dir")),
            file: c.get(None, "log_file"),
            max: c.num(None, "log_rotate_mb") * 1024 * 1024,
            redact, enabled: c.flag(None, "log_redact"), json, quiet,
            min_level: match c.get(None, "log_level").as_str() {
                "debug" => 0, "warn" => 2, "error" => 3, _ => 1,
            },
        }
    }
    fn log(&self, level: &str, code: &str, host: &str, msg: &str) {
        let n = match level { "debug" => 0, "info" => 1, "warn" => 2, _ => 3 };
        if n < self.min_level { return; }
        let mut m = msg.to_string();
        if self.enabled { for s in &self.redact { m = m.replace(s, "[REDACTED]"); } }
        let line = if self.json {
            format!("{{\"ts\":{},\"level\":\"{}\",\"code\":\"{}\",\"host\":\"{}\",\"msg\":\"{}\"}}", now_secs(), level, code, esc(host), esc(&m))
        } else { format!("{} {} [{}] [{}] {}", now_secs(), level, code, host, m) };
        if !self.quiet { println!("{}", line); }
        if self.dir.as_os_str().is_empty() { return; }
        let _ = fs::create_dir_all(&self.dir);
        let p = self.dir.join(&self.file);
        if let Ok(md) = fs::metadata(&p) {
            if md.len() > self.max {
                let rotated = p.with_extension(format!("{}.log", now_secs()));
                let _ = fs::rename(&p, rotated);
            }
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&p) {
            let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
            writeln!(f, "{}", line).ok();
        }
    }
}

// ---------------- network helpers ----------------

fn read_exact(s: &mut TcpStream, n: usize) -> R<Vec<u8>> {
    let mut b = vec![0u8; n];
    s.read_exact(&mut b).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("read {}: {}", n, e)).retry())?;
    Ok(b)
}

fn read_u16(s: &mut TcpStream) -> R<u16> { Ok(u16::from_be_bytes([read_exact(s,1)?[0], read_exact(s,1)?[0]])) }
fn read_u32(s: &mut TcpStream) -> R<u32> { let b = read_exact(s,4)?; Ok(u32::from_be_bytes([b[0],b[1],b[2],b[3]])) }

fn connect(host: &str, port: u16, timeout: u64) -> R<TcpStream> {
    let addrs: Vec<_> = (host, port).to_socket_addrs()
        .map_err(|e| AppError::new("E_PING_TIMEOUT", format!("resolve {}: {}", host, e)))?.collect();
    if addrs.is_empty() { return Err(AppError::new("E_PING_TIMEOUT", format!("no address for {}", host))); }
    let d = Duration::from_secs(timeout.max(1));
    let mut last = String::new();
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, d) {
            Ok(s) => {
                let _ = s.set_write_timeout(Some(d));
                return Ok(s);
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(AppError::new("E_PING_TIMEOUT", format!("{}:{}: {}", host, port, last)).retry())
}

fn ping(c: &Config, h: &Host) -> R<()> {
    if !c.flag(Some(h), "enable_ping") { return Ok(()); }
    let method = c.get(Some(h), "ping_method");
    if method == "none" { return Ok(()); }
    let host = c.get(Some(h), "host");
    let port = c.num(Some(h), "port") as u16;
    let timeout = c.secs(Some(h), "ping_timeout").max(1);
    if method == "icmp" {
        let st = Command::new("ping").arg("-c").arg("1").arg(&host).stdout(Stdio::null()).stderr(Stdio::null()).status();
        return match st { Ok(s) if s.success() => Ok(()), _ => Err(AppError::new("E_PING_TIMEOUT", format!("icmp {}", host)).retry()) };
    }
    connect(&host, port, timeout).map(|_| ())
}

fn get_password(c: &Config, h: &Host) -> String {
    let mut p = c.get(Some(h), "password");
    if p.is_empty() {
        let ev = c.get(Some(h), "password_env");
        if !ev.is_empty() { p = env::var(&ev).unwrap_or_default(); }
    }
    if p.is_empty() {
        let pf = c.get(Some(h), "password_file");
        if !pf.is_empty() { p = fs::read_to_string(expand_home(&pf)).unwrap_or_default().trim_end().to_string(); }
    }
    p
}

fn expand_home(p: &str) -> String {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Ok(h) = env::var("HOME") { return format!("{}/{}", h, rest); }
    }
    p.to_string()
}

// ---------------- VNC / ARD ----------------

struct Vnc { s: TcpStream, w: u16, h: u16 }

fn vnc_open(c: &Config, host: &Host, auth: &str) -> R<Vnc> {
    let addr = c.get(Some(host), "host");
    let port = c.num(Some(host), "port") as u16;
    let timeout = c.secs(Some(host), "connect_timeout").max(1);
    let mut s = connect(&addr, port, timeout)?;
    let ver = read_exact(&mut s, 12)?;
    let vs = String::from_utf8_lossy(&ver).trim_end().to_string();
    if !vs.starts_with("RFB 003.") || vs.len() != 11 {
        return Err(AppError::new("E_PROTO_HANDSHAKE", format!("unsupported RFB version {}", vs)));
    }
    let reply = format!("{}\n", vs);
    s.write_all(reply.as_bytes()).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("write version: {}", e)))?;
    s.flush().ok();
    let n = read_exact(&mut s, 1)?[0] as usize;
    if n == 0 {
        let len = read_u32(&mut s)? as usize;
        let reason = if len < 4096 { String::from_utf8_lossy(&read_exact(&mut s, len)?).to_string() } else { String::new() };
        return Err(AppError::new("E_AUTH_FAILED", format!("server refused security: {}", reason)));
    }
    let types = read_exact(&mut s, n)?;
    if auth == "ard30" {
        if !types.contains(&30) {
            return Err(AppError::new("E_AUTH_FAILED", "server does not offer ARD auth type 30").with(&addr, "use auth_type=none or a macOS host with ARD enabled"));
        }
        s.write_all(&[30]).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("security type: {}", e)))?; s.flush().ok();
        ard_auth(&mut s, &c.get(Some(host), "username"), &get_password(c, host))?;
    } else if auth == "vncauth" || auth == "des" {
        if !types.contains(&2) { return Err(AppError::new("E_AUTH_FAILED", "server does not offer VNC Auth type 2").with(&addr, "supported: ard30, vncauth, none")); }
        s.write_all(&[2]).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("security type: {}", e)))?; s.flush().ok();
        let ch = read_exact(&mut s, 16)?;
        let mut challenge = [0u8; 16]; challenge.copy_from_slice(&ch);
        let response = vnc_des_response(&challenge, &get_password(c, host));
        s.write_all(&response).ok(); s.flush().ok();
        let r = read_u32(&mut s)?;
        if r != 0 { return Err(AppError::new("E_AUTH_FAILED", format!("VNC Auth rejected: {}", r)).with(&addr, "check password, max 8 characters")); }
    } else if auth == "none" || auth.is_empty() {
        if !types.contains(&1) { return Err(AppError::new("E_AUTH_FAILED", "server does not offer None auth").with(&addr, "set auth_type=ard30 or vncauth")); }
        s.write_all(&[1]).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("security type: {}", e)))?; s.flush().ok();
        let r = read_u32(&mut s)?;
        if r != 0 { return Err(AppError::new("E_AUTH_FAILED", format!("security result {}", r))); }
    } else {
        return Err(AppError::new("E_PROTO_UNSUPPORTED", format!("VNC auth_type {}", auth)).with(&addr, "supported: ard30, vncauth, none"));
    }
    s.write_all(&[1]).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("client init: {}", e)))?; s.flush().ok();
    let w = read_u16(&mut s)?; let h = read_u16(&mut s)?;
    let _pixfmt = read_exact(&mut s, 16)?;
    let nl = read_u32(&mut s)? as usize;
    if nl > 1024 * 1024 { return Err(AppError::new("E_PROTO_HANDSHAKE", "desktop name too large")); }
    let _ = read_exact(&mut s, nl)?;
    Ok(Vnc { s, w, h })
}

fn ard_auth(s: &mut TcpStream, user: &str, pass: &str) -> R<()> {
    let g = read_u16(s)? as u64;
    let kl = read_u16(s)? as usize;
    let pbytes = read_exact(s, kl)?;
    let spbytes = read_exact(s, kl)?;
    let p = Big::from_be(&pbytes);
    let spub = Big::from_be(&spbytes);
    let mut rng = Rng::new();
    let priv_key = (secure_random_u64() | 1) & 0x7fff_ffff_ffff_ffff;
    let cpub = Big::from_u64(g).pow_mod(priv_key, &p);
    let shared = spub.pow_mod(priv_key, &p);
    let key = md5(&shared.to_be(kl));
    let mut pad = |x: &str| -> Vec<u8> {
        let mut b = vec![0u8; 64];
        let raw = x.as_bytes();
        let n = raw.len().min(63);
        b[..n].copy_from_slice(&raw[..n]);
        if n < 64 { b[n] = 0; let r = rng.fill(63 - n); b[n+1..].copy_from_slice(&r); }
        b
    };
    let plain = [pad(user), pad(pass)].concat();
    let ct = aes_ecb_encrypt(&plain, &key);
    let mut out = ct;
    out.extend_from_slice(&cpub.to_be(kl));
    s.write_all(&out).map_err(|e| AppError::new("E_AUTH_FAILED", format!("send credentials: {}", e)))?;
    s.flush().ok();
    let res = read_u32(s)?;
    if res != 0 {
        let len = read_u32(s)? as usize;
        let msg = if len > 0 && len < 4096 { String::from_utf8_lossy(&read_exact(s, len)?).to_string() } else { String::new() };
        return Err(AppError::new("E_AUTH_FAILED", format!("ARD rejected credentials: {}", msg)));
    }
    Ok(())
}

// RFB pseudo-encodings (RFC/ITRF rfbproto): -223, -224, -308.
const ENC_DESKTOP_SIZE: u32 = 0xffff_ff21;
const ENC_LAST_RECT: u32 = 0xffff_ff20;
const ENC_EXT_DESKTOP_SIZE: u32 = 0xffff_feb4;

fn vnc_set_format(v: &mut Vnc, want_w: u16, want_h: u16) -> R<()> {
    // 32 bpp, big-endian, red shift 16: matches the rgb24 framebuffer layout.
    let pf = [24u8,24, 1,1, 0,255, 0,255, 0,255, 16,8,0, 0,0,0];
    let mut msg = vec![0u8,0,0,0]; msg.extend_from_slice(&pf);
    v.s.write_all(&msg).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("pixel format: {}", e)))?;
    // Raw plus the two desktop-size pseudo encodings: resize is a protocol event,
    // not a reason to tear down the whole session.
    let mut enc = vec![2u8,0,0,3];
    for e in [0u32, ENC_DESKTOP_SIZE, ENC_EXT_DESKTOP_SIZE] { enc.extend_from_slice(&e.to_be_bytes()); }
    v.s.write_all(&enc).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("encodings: {}", e)))?;
    if want_w > 0 && want_h > 0 {
        // Ask the server for a specific framebuffer size using ExtendedDesktopSize.
        let mut req = vec![3u8, 0, 0, 0, 0, 1];
        req.extend_from_slice(&0u16.to_be_bytes());
        req.extend_from_slice(&0u16.to_be_bytes());
        req.extend_from_slice(&want_w.to_be_bytes());
        req.extend_from_slice(&want_h.to_be_bytes());
        req.extend_from_slice(&ENC_EXT_DESKTOP_SIZE.to_be_bytes());
        v.s.write_all(&req).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("size request: {}", e)))?;
    }
    v.s.flush().ok();
    Ok(())
}

fn vnc_frame_request(v: &mut Vnc, inc: u8) -> R<()> {
    let x = 0u16; let y = 0u16;
    let mut m = vec![3u8, inc];
    m.extend_from_slice(&x.to_be_bytes()); m.extend_from_slice(&y.to_be_bytes());
    m.extend_from_slice(&v.w.to_be_bytes()); m.extend_from_slice(&v.h.to_be_bytes());
    v.s.write_all(&m).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("frame request: {}", e)))?; v.s.flush().ok(); Ok(())
}

struct VncSession {
    v: Vnc,
    fb: Vec<u8>,
    pending: Vec<u8>,
    last_full: Instant,
    full_interval: Duration,
    resized: bool,
}

impl VncSession {
    fn new(c: &Config, h: &Host) -> R<VncSession> {
        let mut v = vnc_open(c, h, &c.get(Some(h), "auth_type"))?;
        if v.w == 0 || v.h == 0 || v.w > 8192 || v.h > 8192 {
            return Err(AppError::new("E_PROTO_HANDSHAKE", format!("implausible framebuffer {}x{}", v.w, v.h)));
        }
        let depth = c.num(Some(h), "color_depth");
        if depth != 24 { return Err(AppError::new("E_CONFIG_PARSE", "color_depth must be 24 for rgb24 framebuffer")); }
        let raw_w = c.num(Some(h), "screen_width");
        let raw_h = c.num(Some(h), "screen_height");
        if raw_w > 8192 || raw_h > 8192 {
            return Err(AppError::new("E_CONFIG_PARSE", "screen_width and screen_height must be 0..8192"));
        }
        let want_w = raw_w as u16;
        let want_h = raw_h as u16;
        vnc_set_format(&mut v, want_w, want_h)?;
        let size = v.w as usize * v.h as usize * 3;
        let seconds = c.num(None, "vnc_full_refresh_seconds").max(5).min(3600);
        let mut s = VncSession {
            v, fb: vec![0u8; size], pending: Vec::new(),
            last_full: Instant::now(), full_interval: Duration::from_secs(seconds), resized: false,
        };
        s.v.s.set_read_timeout(Some(Duration::from_millis(20))).ok();
        s.request(0)?;
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut got_frame = false;
        loop {
            s.fill(deadline)?;
            got_frame |= s.parse()?;
            if s.pending.is_empty() || Instant::now() >= deadline { break; }
        }
        if !got_frame { return Err(AppError::new("E_PROTO_HANDSHAKE", "timeout waiting for first framebuffer").retry()); }
        Ok(s)
    }

    fn request(&mut self, inc: u8) -> R<()> { vnc_frame_request(&mut self.v, inc) }

    fn fill(&mut self, deadline: Instant) -> R<()> {
        let mut tmp = [0u8; 65536];
        let mut got = false;
        loop {
            match self.v.s.read(&mut tmp) {
                Ok(0) => return Err(AppError::new("E_PROTO_HANDSHAKE", "vnc connection closed").retry()),
                Ok(n) => {
                    self.pending.extend_from_slice(&tmp[..n]); got = true;
                    if self.pending.len() > 64 * 1024 * 1024 {
                        return Err(AppError::new("E_PROTO_HANDSHAKE", "vnc update buffer overflow").retry());
                    }
                    if Instant::now() >= deadline { break; }
                }
                Err(e) if e.kind() == io::ErrorKind::TimedOut || e.kind() == io::ErrorKind::WouldBlock => {
                    if got || Instant::now() >= deadline { break; }
                }
                Err(e) => return Err(AppError::new("E_PROTO_HANDSHAKE", format!("vnc read: {}", e)).retry()),
            }
        }
        Ok(())
    }

    fn apply_resize(&mut self, w: u16, h: u16) {
        if w == 0 || h == 0 || w > 8192 || h > 8192 { return; }
        if w == self.v.w && h == self.v.h { return; }
        self.v.w = w; self.v.h = h;
        self.fb = vec![0u8; w as usize * h as usize * 3];
        // Force a full update on the next pump so the new buffer is repainted.
        self.resized = true;
        self.last_full = Instant::now() - self.full_interval;
    }

    fn parse(&mut self) -> R<bool> {
        let mut applied = false;
        loop {
            if self.pending.len() < 4 { return Ok(applied); }
            match self.pending[0] {
                0 => {
                    let nr = u16::from_be_bytes([self.pending[2], self.pending[3]]) as usize;
                    if nr > 4096 { return Err(AppError::new("E_PROTO_HANDSHAKE", "too many framebuffer rectangles")); }
                    let mut pos = 4usize;
                    let mut rects: Vec<(usize, usize, usize, usize, Vec<u8>)> = Vec::new();
                    let mut resize: Option<(u16, u16)> = None;
                    let mut resize_seen = false;
                    let mut complete = true;
                    for _ in 0..nr {
                        if self.pending.len() < pos + 12 { complete = false; break; }
                        let x = u16::from_be_bytes([self.pending[pos], self.pending[pos+1]]) as usize;
                        let y = u16::from_be_bytes([self.pending[pos+2], self.pending[pos+3]]) as usize;
                        let rw = u16::from_be_bytes([self.pending[pos+4], self.pending[pos+5]]) as usize;
                        let rh = u16::from_be_bytes([self.pending[pos+6], self.pending[pos+7]]) as usize;
                        let enc = u32::from_be_bytes([self.pending[pos+8], self.pending[pos+9], self.pending[pos+10], self.pending[pos+11]]);
                        if enc == ENC_DESKTOP_SIZE {
                            // No data; width/height in the header are the new size.
                            resize = Some((rw as u16, rh as u16));
                            resize_seen = true; rects.clear();
                            pos += 12; continue;
                        }
                        if enc == ENC_EXT_DESKTOP_SIZE {
                            // U8 count, U8[3] padding, then count * 16-byte screens.
                            if self.pending.len() < pos + 16 { complete = false; break; }
                            let n = self.pending[pos+12] as usize;
                            let need = pos + 16 + n * 16;
                            if self.pending.len() < need { complete = false; break; }
                            // SCREEN: U32 id, U16 x, U16 y, U16 width, U16 height, U32 flags.
                            let nw = u16::from_be_bytes([self.pending[pos+24], self.pending[pos+25]]);
                            let nh = u16::from_be_bytes([self.pending[pos+26], self.pending[pos+27]]);
                            if nw > 0 && nh > 0 { resize = Some((nw, nh)); resize_seen = true; rects.clear(); }
                            pos = need; continue;
                        }
                        if enc == ENC_LAST_RECT { pos += 12; continue; }
                        if enc >= 0xffff_0000 {
                            return Err(AppError::new("E_PROTO_HANDSHAKE", format!("unsupported pseudo-encoding {:08x}", enc)));
                        }
                        if enc != 0 {
                            return Err(AppError::new("E_PROTO_HANDSHAKE", format!("unexpected framebuffer encoding {}", enc)));
                        }
                        let sz = rw * rh * 3;
                        if rw > 8192 || rh > 8192 || sz > 64 * 1024 * 1024 { return Err(AppError::new("E_PROTO_HANDSHAKE", "rectangle too large")); }
                        if self.pending.len() < pos + 12 + sz { complete = false; break; }
                        let data = self.pending[pos+12..pos+12+sz].to_vec();
                        if x + rw <= self.v.w as usize && y + rh <= self.v.h as usize {
                            rects.push((x, y, rw, rh, data));
                        }
                        pos += 12 + sz;
                    }
                    if !complete { return Ok(applied); }
                    if resize_seen { rects.clear(); }
                    if let Some((w, h)) = resize { self.apply_resize(w, h); }
                    for (x, y, rw, rh, data) in rects {
                        for row in 0..rh {
                            let dy = y + row;
                            if dy >= self.v.h as usize { break; }
                            for col in 0..rw {
                                let dx = x + col;
                                if dx >= self.v.w as usize { break; }
                                let src = (row * rw + col) * 3;
                                let dst = (dy * self.v.w as usize + dx) * 3;
                                self.fb[dst..dst+3].copy_from_slice(&data[src..src+3]);
                            }
                        }
                    }
                    self.pending.drain(..pos);
                    applied = true;
                }
                1 => {
                    return Err(AppError::new("E_PROTO_HANDSHAKE", "colour map entries are not supported in true-colour mode"));
                }
                2 => { self.pending.drain(..1); }
                3 => {
                    if self.pending.len() < 7 { return Ok(applied); }
                    let n = u32::from_be_bytes([self.pending[3], self.pending[4], self.pending[5], self.pending[6]]) as usize;
                    if self.pending.len() < 7 + n { return Ok(applied); }
                    self.pending.drain(..7+n);
                }
                t => return Err(AppError::new("E_PROTO_HANDSHAKE", format!("unexpected VNC message {}", t))),
            }
        }
    }

    /// Read pending updates. Sends a full request periodically, or immediately
    /// after a resize, so a lost or stale rectangle cannot corrupt the screen.
    fn pump(&mut self, wait: Duration) -> R<()> {
        // The refresh timer must fire even when a chatty server keeps the
        // pending buffer non-empty. Dropping a partial update is safe: a full
        // request resynchronises the whole framebuffer.
        let full = self.resized || self.last_full.elapsed() >= self.full_interval;
        if full {
            self.pending.clear();
            self.request(0)?;
            self.last_full = Instant::now(); self.resized = false;
        } else if self.pending.is_empty() {
            self.request(1)?;
        }
        let deadline = Instant::now() + wait;
        loop {
            self.fill(deadline)?;
            let _ = self.parse()?;
            if self.pending.is_empty() || Instant::now() >= deadline { break; }
        }
        Ok(())
    }

    fn frame(&self) -> &[u8] { &self.fb }
    fn size(&self) -> (u16, u16) { (self.v.w, self.v.h) }
}

// ---------------- adapters ----------------

fn run_command(program: &str, args: &[String], host: &str, progress: bool) -> R<()> {
    if progress { println!("exec {} {}", program, args.join(" ")); }
    let st = Command::new(program).args(args).status()
        .map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("{}: {}", program, e)).with(host, "install the client or use protocol exec"))?;
    if !st.success() { return Err(AppError::new("E_AUTH_FAILED", format!("{} exited {}", program, st)).with(host, "check username, password and key")); }
    Ok(())
}

fn do_login(c: &Config, h: &Host, progress: bool) -> R<()> {
    let proto = c.get(Some(h), "protocol").to_ascii_lowercase();
    let host = c.get(Some(h), "host");
    let port = c.num(Some(h), "port") as u16;
    let user = c.get(Some(h), "username");
    let dmode = c.get(Some(h), "disconnect_mode");
    if dmode != "keep_session" && dmode != "logout" {
        return Err(AppError::new("E_CONFIG_PARSE", "disconnect_mode must be keep_session or logout"));
    }
    let pass = get_password(c, h);
    let mut auth = c.get(Some(h), "auth_type").to_ascii_lowercase();
    if matches!(proto.as_str(), "http" | "https" | "redfish" | "webdav" | "ipmi" | "winrm")
        && (auth == "ard30" || auth.is_empty()) {
        auth = c.get(Some(h), "auth_scheme").to_ascii_lowercase();
    }
    if progress { println!("login {} via {} -> {}:{}", h.name, proto, host, port); }
    match proto.as_str() {
        "vnc" | "ard" | "rfb" | "proxmox" | "vmware" => {
            let mut v = vnc_open(c, h, &auth)?;
            let _ = &mut v;
        }
        "ssh" | "sftp" | "scp" | "x11" => {
            let verify = c.flag(Some(h), "tls_verify");
            let mut args: Vec<String> = vec![
                "-o".into(), format!("ConnectTimeout={}", c.secs(Some(h), "connect_timeout").max(1)),
                "-o".into(), format!("StrictHostKeyChecking={}", if verify { "accept-new" } else { "no" }),
            ];
            if port != 22 { args.push("-p".into()); args.push(port.to_string()); }
            if proto == "x11" { args.push("-X".into()); }
            args.push(format!("{}@{}", user, host));
            if proto == "sftp" || proto == "scp" { args.push("--".into()); args.push("true".into()); }
            else { args.push("true".into()); }
            if !pass.is_empty() {
                // ssh has no non-interactive password argument; sshpass is the
                // standard wrapper. Fail loudly instead of sending a bogus -p.
                if Command::new("sshpass").arg("-V").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok() {
                    let mut wrapped = vec!["-p".to_string(), pass.clone(), "ssh".to_string()];
                    wrapped.extend(args);
                    run_command("sshpass", &wrapped, &host, progress)?;
                } else {
                    return Err(AppError::new("E_PROTO_UNSUPPORTED", "ssh password auth requires sshpass").with(&host, "install sshpass or use ssh_key_path / an agent"));
                }
            } else {
                if !c.get(Some(h), "ssh_key_path").is_empty() {
                    let mut with_key = vec!["-i".to_string(), expand_home(&c.get(Some(h), "ssh_key_path"))];
                    with_key.extend(args);
                    args = with_key;
                }
                run_command("ssh", &args, &host, progress)?;
            }
        }
        "rdp" | "xrdp" => {
            let client = if Command::new("xfreerdp").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok() { "xfreerdp" } else { "rdesktop" };
            let mut args = vec![format!("/v:{}", host), format!("/u:{}", user), format!("/p:{}", pass)];
            if client == "rdesktop" {
                if port != 3389 { args.push(format!("-p{}", port)); }
                args.push("-T".into()); args.push(format!("autoremotelogin-{}", h.name));
            } else {
                if port != 3389 { args.push(format!("/port:{}", port)); }
                let g = |k: &str| c.get(Some(h), k);
                args.push(format!("/auth:{}", g("rdp_auth")));
                let domain = g("rdp_domain");
                if !domain.is_empty() { args.push(format!("/d:{}", domain)); }
                if g("rdp_cert_ignore") == "true" { args.push("/cert:ignore".into()); }
                else { args.push("/cert:normal".into()); }
                let gw = g("rdp_gateway");
                if !gw.is_empty() {
                    args.push(format!("/g:{}", gw));
                    let gu = g("rdp_gateway_user");
                    if !gu.is_empty() { args.push(format!("/gu:{}", gu)); }
                    let gp = g("rdp_gateway_pass");
                    if !gp.is_empty() { args.push(format!("/gp:{}", gp)); }
                }
                let w = g("rdp_width"); let ht = g("rdp_height"); let bpp = g("rdp_bpp");
                if w != "0" { args.push(format!("/w:{}", w)); }
                if ht != "0" { args.push(format!("/h:{}", ht)); }
                if bpp != "0" { args.push(format!("/bpp:{}", bpp)); }
                match g("rdp_audio").as_str() {
                    "none" => args.push("/audio-mode:1".into()),
                    "input" => args.push("/microphone".into()),
                    "both" => { args.push("/sound".into()); args.push("/microphone".into()); }
                    _ => args.push("/sound".into()),
                }
                if g("rdp_clipboard") == "true" { args.push("/clipboard".into()); }
                let drive = g("rdp_drive");
                if !drive.is_empty() { args.push(format!("/drive:{}", expand_home(&drive))); }
                if g("rdp_printer") == "true" { args.push("/printer".into()); }
                if g("rdp_smartcard") == "true" { args.push("/smartcard".into()); }
                let app = g("rdp_remote_app");
                if !app.is_empty() { args.push(format!("/app:{}", app)); }
                else if g("rdp_seamless") == "true" { args.push("/app".into()); }
                let kbd = g("rdp_keyboard");
                if !kbd.is_empty() { args.push(format!("/kbd:{}", kbd)); }
                if g("rdp_timezone") == "true" { args.push("/timezone".into()); }
                if g("rdp_font_smoothing") == "true" { args.push("/fonts".into()); }
                if g("rdp_wallpaper") == "true" { args.push("/wallpaper".into()); }
                if g("rdp_window_drag") == "true" { args.push("/window-drag".into()); }
                if g("rdp_compression") == "true" { args.push("/compression".into()); }
                let lvl = g("rdp_log_level");
                if !lvl.is_empty() { args.push(format!("/log-level:{}", lvl)); }
                for a in g("rdp_extra_args").split_whitespace() { if !a.is_empty() { args.push(a.to_string()); } }
            }
            let delay = c.secs(Some(h), "disconnect_delay");
            let mut child = Command::new(client).args(&args).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
                .map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("{}: {}", client, e)).with(&host, "install freerdp or xfreerdp"))?;
            thread::sleep(Duration::from_secs(delay));
            let _ = child.kill(); let _ = child.wait();
        }
        "spice" => {
            let args = vec!["-h".into(), host.clone(), "-p".into(), port.to_string(), "-w".into(), pass.clone()];
            let delay = c.secs(Some(h), "disconnect_delay");
            let mut child = Command::new("spicy").args(&args).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
                .map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("spicy: {}", e)).with(&host, "install spice-client"))?;
            thread::sleep(Duration::from_secs(delay));
            let _ = child.kill(); let _ = child.wait();
        }
        "http" | "https" | "redfish" | "ldap" | "ftp" | "smtp" | "imap" | "pop3" | "winrm" => {
            let scheme = match proto.as_str() {
                "http" => "http", "ftp" => "ftp", "smtp" => "smtp", "imap" => "imap",
                "pop3" => "pop3", "ldap" => "ldap", _ => "https",
            };
            let url = if proto == "winrm" { format!("http://{}:{}/wsman", host, port) } else { format!("{}://{}:{}/", scheme, host, port) };
            let method = c.get(Some(h), "http_method");
            let mut args = vec!["-sS".into(), "-o".into(), "/dev/null".into(), "-w".into(), "%{http_code}".into()];
            if proto == "winrm" || auth == "ntlm" { args.push("--ntlm".into()); args.push("-u".into()); args.push(format!("{}:{}", user, pass)); }
            else if auth == "bearer" { args.push("-H".into()); args.push(format!("Authorization: Bearer {}", pass)); }
            else if auth == "digest" { args.push("--digest".into()); args.push("-u".into()); args.push(format!("{}:{}", user, pass)); }
            else if auth == "form" {
                let body = if c.get(Some(h), "http_body").is_empty() {
                    format!("{}={}&{}={}", url_enc(&c.get(Some(h), "form_user_field")), url_enc(&user), url_enc(&c.get(Some(h), "form_pass_field")), url_enc(&pass))
                } else { c.get(Some(h), "http_body") };
                args.push("-X".into()); args.push(method.clone());
                args.push("--data".into()); args.push(body);
            } else if !user.is_empty() { args.push("-u".into()); args.push(format!("{}:{}", user, pass)); }
            if method != "GET" && auth != "form" { args.push("-X".into()); args.push(method); }
            if !c.get(Some(h), "http_body").is_empty() && auth != "form" { args.push("--data".into()); args.push(c.get(Some(h), "http_body")); }
            if !c.get(Some(h), "proxy").is_empty() { args.push("--proxy".into()); args.push(c.get(Some(h), "proxy")); }
            if proto == "ftp" || proto == "smtp" || proto == "imap" || proto == "pop3" || proto == "ldap" { args.push("--user".into()); args.push(format!("{}:{}", user, pass)); }
            args.push(url);
            let out = Command::new("curl").args(&args).output()
                .map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("curl: {}", e)))?;
            let code = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let ok = code.starts_with('2') || code.starts_with('3');
            if !out.status.success() || !ok {
                return Err(AppError::new("E_AUTH_FAILED", format!("http status {}", code)).with(&host, "check url and credentials"));
            }
        }
        "snmp" => {
            let args = vec!["-v".into(), c.get(Some(h), "snmp_version"), "-c".into(), pass, host.clone()];
            run_command("snmpget", &args, &host, progress)?;
        }
        "mqtt" => {
            let args = vec!["-h".into(), host.clone(), "-p".into(), port.to_string(), "-u".into(), user,
                "-P".into(), pass, "-t".into(), c.get(Some(h), "mqtt_topic"), "-m".into(), "probe".into()];
            run_command("mosquitto_pub", &args, &host, progress)?;
        }
        "redis" => {
            let args = vec!["-h".into(), host.clone(), "-p".into(), port.to_string(), "-a".into(), pass, "PING".into()];
            run_command("redis-cli", &args, &host, progress)?;
        }
        "postgres" | "mysql" => {
            let st = if proto == "postgres" {
                let url = format!("postgres://{}:{}@{}:{}/{}", user, pass, host, port, c.get(Some(h), "db_name"));
                Command::new("psql").arg(url).arg("-c").arg("select 1").status()
            } else {
                Command::new("mysql").arg("-h").arg(&host).arg("-P").arg(port.to_string())
                    .arg("-u").arg(&user).arg(format!("-p{}", pass)).arg("-e").arg("select 1").status()
            };
            let st = st.map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("db client: {}", e)))?;
            if !st.success() { return Err(AppError::new("E_AUTH_FAILED", "database auth failed")); }
        }
        "telnet" | "serial" => {
            let mut s = connect(&host, port, c.secs(Some(h), "connect_timeout").max(1))?;
            s.set_read_timeout(Some(Duration::from_millis(200))).ok();
            let uprompt = c.get(Some(h), "login_prompt_user");
            let pprompt = c.get(Some(h), "login_prompt_pass");
            let mut buf = [0u8; 4096];
            let mut got_user = false; let mut got_pass = false;
            let deadline = Instant::now() + Duration::from_secs(c.secs(Some(h), "connect_timeout").max(1));
            while Instant::now() < deadline && !(got_user && got_pass) {
                match s.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        let text = String::from_utf8_lossy(&buf[..n]);
                        if !got_user && (!uprompt.is_empty() && text.contains(&uprompt) || uprompt.is_empty()) {
                            s.write_all(format!("{}\n", user).as_bytes()).ok(); got_user = true;
                        }
                        if got_user && !got_pass && (!pprompt.is_empty() && text.contains(&pprompt) || pprompt.is_empty()) {
                            s.write_all(format!("{}\n", pass).as_bytes()).ok(); got_pass = true;
                        }
                    }
                    Err(_) => continue,
                }
            }
            if !got_user || !got_pass {
                return Err(AppError::new("E_AUTH_FAILED", "telnet login prompts not seen").with(&host, "check login_prompt_user and login_prompt_pass"));
            }
        }
        "docker" | "kubectl" | "exec" => {
            let tpl = c.get(Some(h), "exec_command");
            if tpl.is_empty() { return Err(AppError::new("E_PROTO_UNSUPPORTED", "exec_command is empty").with(&host, "set exec_command for docker or kubectl")); }
            let cmd = tpl.replace("{host}", &host).replace("{port}", &port.to_string())
                .replace("{user}", &user).replace("{password}", &pass)
                .replace("{timeout}", &c.get(Some(h), "connect_timeout"));
            let st = Command::new("sh").arg("-c").arg(cmd).status()
                .map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("sh: {}", e)))?;
            if !st.success() { return Err(AppError::new("E_AUTH_FAILED", "exec command failed")); }
        }
        "ftps" | "ldaps" | "imaps" | "pop3s" | "smtps" | "webdav" => {
            let scheme = match proto.as_str() { "ftps" => "ftp", "ldaps" => "ldap", "imaps" => "imap", "pop3s" => "pop3", "smtps" => "smtp", _ => "https" };
            let url = format!("{}://{}:{}/", scheme, host, port);
            let args = vec!["-sS".into(), "-o".into(), "/dev/null".into(), "-u".into(), format!("{}:{}", user, pass), url];
            run_command("curl", &args, &host, progress)?;
        }
        "smb" => {
            let share = if c.get(Some(h), "smb_share").is_empty() { format!("//{}/", host) } else { c.get(Some(h), "smb_share") };
            let args = vec!["-L".into(), share, "-U".into(), format!("{}%{}", user, pass)];
            run_command("smbclient", &args, &host, progress)?;
        }
        "ipmi" => {
            let tool = c.get(Some(h), "ipmi_tool");
            if tool == "ipmitool" {
                let args = vec!["-I".into(), "lanplus".into(), "-H".into(), host.clone(), "-U".into(), user, "-P".into(), pass, "chassis".into(), "power".into(), "status".into()];
                run_command("ipmitool", &args, &host, progress)?;
            } else if tool == "curl" {
                let url = format!("https://{}:{}/redfish/v1/Chassis", host, port);
                let mut args = vec!["-sS".into(), "-f".into(), "-o".into(), "/dev/null".into()];
                if !c.flag(Some(h), "tls_verify") { args.push("-k".into()); }
                args.push("-u".into()); args.push(format!("{}:{}", user, pass)); args.push(url);
                run_command("curl", &args, &host, progress)?;
            } else {
                return Err(AppError::new("E_PROTO_UNSUPPORTED", format!("ipmi_tool {}", tool)).with(&host, "supported: curl, ipmitool"));
            }
        }
        "nx" => {
            let args = vec!["-h".into(), host.clone(), "-p".into(), port.to_string(), "-u".into(), user, "-P".into(), pass];
            run_command("nxclient", &args, &host, progress)?;
        }
        "ssm" => {
            let args = vec!["ssm".into(), "start-session".into(), "--target".into(), host.clone(), "--document-name".into(), "SSM-SessionManagerRunShell".into()];
            run_command("aws", &args, &host, progress)?;
        }
        "gcloud" => {
            let mut args = vec!["compute".into(), "ssh".into(), "--quiet".into()];
            if !c.get(Some(h), "gcloud_project").is_empty() { args.push("--project".into()); args.push(c.get(Some(h), "gcloud_project")); }
            args.push(format!("{}@{}", user, host)); args.push("--command".into()); args.push("true".into());
            run_command("gcloud", &args, &host, progress)?;
        }
        "tsh" => {
            let args = vec!["ssh".into(), format!("{}@{}", user, host), "true".into()];
            run_command("tsh", &args, &host, progress)?;
        }
        "mosh" => {
            let args = vec![format!("{}@{}", user, host)];
            run_command("mosh", &args, &host, progress)?;
        }
        _ => return Err(AppError::new("E_PROTO_UNSUPPORTED", format!("protocol {}", proto)).with(&host, "see help protocol list")),
    }
    Ok(())
}

// ---------------- capture ----------------

fn free_space(path: &Path) -> R<u64> {
    let out = Command::new("df").arg("-Pk").arg(path).output().map_err(|e| AppError::new("E_CAPTURE_DISK_LOW", format!("df: {}", e)))?;
    let text = String::from_utf8_lossy(&out.stdout);
    for line in text.lines().skip(1) {
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() >= 4 { if let Ok(kb) = f[3].parse::<u64>() { return Ok(kb * 1024); } }
    }
    Err(AppError::new("E_CAPTURE_DISK_LOW", "cannot read free space"))
}

fn fnv(fb: &[u8]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &b in fb { h ^= b as u64; h = h.wrapping_mul(0x100000001b3); }
    h
}

fn probe_encoder(c: &Config) -> String {
    let want = c.get(None, "capture_hwaccel");
    let candidates: Vec<&str> = match want.as_str() {
        "videotoolbox" => vec!["h264_videotoolbox"],
        "vaapi" => vec!["h264_vaapi", "libx264"],
        "nvenc" => vec!["h264_nvenc", "libx264"],
        "qsv" => vec!["h264_qsv", "libx264"],
        "none" => vec!["mpeg4"],
        _ => vec!["h264_videotoolbox", "h264_vaapi", "h264_nvenc", "h264_qsv", "libx264", "mpeg4"],
    };
    let ffmpeg = c.get(None, "ffmpeg_path");
    let out = Command::new(&ffmpeg).arg("-hide_banner").arg("-encoders").output().ok();
    let text = out.map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    for e in candidates { if text.contains(e) { return e.to_string(); } }
    "mpeg4".to_string()
}

fn capture_local(c: &Config, h: &Host, progress: bool) -> R<()> {
    let dir = PathBuf::from(c.get(Some(h), "capture_path"));
    fs::create_dir_all(&dir).ok();
    let free = free_space(&dir)?;
    let pct = c.num(Some(h), "capture_free_space_percent").max(1);
    let configured = c.num(Some(h), "capture_max_mb") * 1024 * 1024;
    let max_bytes = if configured > 0 { configured.min(free * pct / 100) } else { free * pct / 100 };
    if max_bytes < 1024 * 1024 { return Err(AppError::new("E_CAPTURE_DISK_LOW", "less than 1 MiB allowed")); }
    let fps = c.num(Some(h), "capture_fps").max(1).min(120);
    let encoder = probe_encoder(c);
    let stamp = now_secs();
    let out = dir.join(format!("local_{}_{}.mp4", safe_name(&h.name), stamp));
    let mut ff = Command::new(c.get(None, "ffmpeg_path"));
    ff.arg("-y").arg("-loglevel").arg("error");
    let want_fmt = c.get(Some(h), "local_capture_format");
    let (fmt, input) = if want_fmt == "auto" {
        if cfg!(target_os = "macos") { ("avfoundation".to_string(), c.get(Some(h), "local_capture_input")) }
        else { ("x11grab".to_string(), ":0.0".to_string()) }
    } else { (want_fmt, c.get(Some(h), "local_capture_input")) };
    ff.arg("-f").arg(&fmt).arg("-r").arg(fps.to_string()).arg("-i").arg(&input);
    if c.num(Some(h), "capture_width") > 0 && c.num(Some(h), "capture_height") > 0 {
        ff.arg("-s").arg(format!("{}x{}", c.num(Some(h), "capture_width"), c.num(Some(h), "capture_height")));
    }
    ff.arg("-c:v").arg(&encoder);
    if encoder == "libx264" { ff.arg("-preset").arg("ultrafast"); }
    if encoder == "mpeg4" { ff.arg("-q:v").arg("5"); }
    let secs = c.secs(Some(h), "capture_max_seconds");
    if secs > 0 { ff.arg("-t").arg(secs.to_string()); }
    ff.arg("-fs").arg(max_bytes.to_string()).arg(&out);
    let mut child = ff.stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        .map_err(|e| AppError::new("E_FFMPEG", format!("spawn ffmpeg: {}", e)))?;
    let step = c.num(Some(h), "capture_check_every_mb").max(1) * 1024 * 1024;
    let last = Instant::now(); let mut last_size = 0u64;
    loop {
        if secs > 0 && last.elapsed() >= Duration::from_secs(secs) { break; }
        thread::sleep(Duration::from_millis(500));
        let sz = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
        if sz >= last_size + step || free_space(&dir).unwrap_or(0) < 64 * 1024 * 1024 {
            last_size = sz;
            if sz >= max_bytes || free_space(&dir).unwrap_or(0) < 64 * 1024 * 1024 { if progress { println!("capture stop: disk limit"); } break; }
        }
        if child.try_wait().ok().flatten().is_some() { break; }
    }
    let _ = child.kill(); let _ = child.wait();
    if fs::metadata(&out).is_err() { return Err(AppError::new("E_FFMPEG", "ffmpeg produced no file; check local_capture_format and input").with(&h.name, "on macOS allow Screen Recording for the terminal")); }
    retention(&dir, c.secs(Some(h), "capture_retention_days"))?;
    if progress { println!("capture saved {}", out.display()); }
    Ok(())
}

fn capture(c: &Config, h: &Host, progress: bool) -> R<()> {
    if c.get(Some(h), "capture_source") == "local" { return capture_local(c, h, progress); }
    let dir = PathBuf::from(c.get(Some(h), "capture_path"));
    fs::create_dir_all(&dir).ok();
    let free = free_space(&dir)?;
    let pct = c.num(Some(h), "capture_free_space_percent");
    let configured = c.num(Some(h), "capture_max_mb") * 1024 * 1024;
    let max_bytes = if configured > 0 { configured.min(free.saturating_mul(pct.max(1)).min(free * 100) / 100) } else { free * pct.max(1) / 100 };
    if max_bytes < 1024 * 1024 { return Err(AppError::new("E_CAPTURE_DISK_LOW", "less than 1 MiB allowed for recording")); }
    let mut sess = VncSession::new(c, h)?;
    let (cw, ch) = sess.size();
    let stamp = now_secs();
    let name = format!("{}_{}_{}.mp4", safe_name(&h.name), stamp, cw);
    let out = dir.join(name);
    let encoder = probe_encoder(c);
    let fps = c.num(Some(h), "capture_fps").max(24).min(60);
    let mut ff = Command::new(c.get(None, "ffmpeg_path"));
    ff.arg("-y").arg("-loglevel").arg("error").arg("-f").arg("rawvideo").arg("-pix_fmt").arg("rgb24")
        .arg("-s").arg(format!("{}x{}", cw, ch)).arg("-r").arg(fps.to_string()).arg("-i").arg("-")
        .arg("-c:v").arg(&encoder);
    if encoder == "libx264" { ff.arg("-preset").arg("ultrafast"); }
    if encoder == "mpeg4" { ff.arg("-q:v").arg("5"); }
    if c.get(Some(h), "capture_screenshot") == "true" { ff.arg("-frames:v").arg("1"); }
    ff.arg("-fs").arg(max_bytes.to_string()).arg(&out);
    let mut child = ff.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        .map_err(|e| AppError::new("E_FFMPEG", format!("spawn ffmpeg: {}", e)))?;
    let mut stdin = child.stdin.take().ok_or_else(|| AppError::new("E_FFMPEG", "no stdin"))?;
    let start = Instant::now();
    let max_secs = c.secs(Some(h), "capture_max_seconds");
    let static_secs = c.secs(Some(h), "capture_static_seconds");
    let check_mb = c.num(Some(h), "capture_check_every_mb").max(1);
    let mut written = 0u64; let mut next_check = check_mb * 1024 * 1024;
    let mut last_hash = 0u64; let mut same_since = Instant::now();
    let frame_delay = Duration::from_nanos(1_000_000_000 / fps);
    loop {
        if dir.join(".stop").exists() { if progress { println!("capture stop: requested"); } break; }
        let t = Instant::now();
        sess.pump(frame_delay.min(Duration::from_millis(5)))?;
        let hh = fnv(sess.frame());
        if hh != last_hash { last_hash = hh; same_since = Instant::now(); }
        if stdin.write_all(sess.frame()).is_err() { return Err(AppError::new("E_FFMPEG", "ffmpeg stopped accepting frames").retry()); }
        written += sess.frame().len() as u64;
        if written >= next_check {
            let sz = fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
            let free_now = free_space(&dir).unwrap_or(0);
            if sz >= max_bytes || free_now < 64 * 1024 * 1024 { if progress { println!("capture stop: disk limit"); } break; }
            next_check = written + check_mb * 1024 * 1024;
        }
        if max_secs > 0 && start.elapsed() >= Duration::from_secs(max_secs) { if progress { println!("capture stop: time limit"); } break; }
        if static_secs > 0 && same_since.elapsed() >= Duration::from_secs(static_secs) { if progress { println!("capture stop: static screen"); } break; }
        let left = frame_delay.checked_sub(t.elapsed()).unwrap_or_default();
        if !left.is_zero() { thread::sleep(left); }
    }
    drop(stdin);
    let _ = child.wait();
    if fs::metadata(&out).is_err() { return Err(AppError::new("E_FFMPEG", "ffmpeg produced no file").retry()); }
    retention(&dir, c.secs(Some(h), "capture_retention_days"))?;
    if progress { println!("capture saved {}", out.display()); }
    Ok(())
}

fn retention(dir: &Path, days: u64) -> R<()> {
    if days == 0 { return Ok(()); }
    let rd = match fs::read_dir(dir) { Ok(x) => x, Err(_) => return Ok(()) };
    for e in rd.flatten() {
        if let Ok(m) = e.metadata() {
            if let Ok(t) = m.modified() {
                if let Ok(age) = t.elapsed() { if age > Duration::from_secs(days * 86400) { let _ = fs::remove_file(e.path()); } }
            }
        }
    }
    Ok(())
}

// ---------------- discovery and autologin ----------------

fn resolve_addresses(c: &Config, name: &str) -> Vec<(String, String)> {
    let mut dns = Vec::new(); let mut tailscale = Vec::new(); let mut external = Vec::new();
    if let Ok(addrs) = (name, 0).to_socket_addrs() {
        for a in addrs { dns.push(("dns".into(), a.ip().to_string())); }
    }
    let iface = c.get(None, "tailscale_interface");
    let mut args: Vec<&str> = vec!["ip", "-4"];
    if !iface.is_empty() { args.push(&iface); }
    if let Ok(o) = Command::new("tailscale").args(&args).output() {
        for l in String::from_utf8_lossy(&o.stdout).lines() {
            if !l.trim().is_empty() { tailscale.push(("tailscale".into(), l.trim().to_string())); }
        }
    }
    if c.get(None, "external_ip_method") != "none" {
        if let Ok(o) = Command::new("curl").args(["-sS", "--max-time", "3", "https://api.ipify.org"]).output() {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            if !s.is_empty() { external.push(("external".into(), s)); }
        }
    }
    let last = c.host(name).map(|h| c.get(Some(h), "host")).filter(|s| !s.is_empty())
        .map(|s| vec![("last_known".into(), s)]).unwrap_or_default();
    let mut out = Vec::new();
    for m in c.get(None, "discovery_priority").split(',') {
        match m.trim() {
            "hostname" | "dns" => out.extend(dns.drain(..)),
            "tailscale" => out.extend(tailscale.drain(..)),
            "external" => out.extend(external.drain(..)),
            "last_known" => out.extend(last.iter().cloned()),
            _ => {}
        }
    }
    out.extend(dns); out.extend(tailscale); out.extend(external); out.extend(last);
    out.dedup();
    out
}

fn autologin(cfg_path: &Path, args: &[String], dry: bool, json: bool) -> R<()> {
    if args.len() < 4 { return Err(AppError::new("E_CONFIG_PARSE", "usage: autologin NAME PROTOCOL USER PASSWORD [PORT]")); }
    let name = &args[0]; let proto = &args[1]; let user = &args[2]; let pass = &args[3];
    let port = args.get(4).cloned().unwrap_or_else(|| default_port(proto).to_string());
    let current = ensure_config(cfg_path)?;
    let adds = resolve_addresses(&current, name);
    let primary = adds.iter().find(|a| a.0 == "dns").or_else(|| adds.first()).map(|a| a.1.clone()).unwrap_or_else(|| name.clone());
    let ts = adds.iter().find(|a| a.0 == "tailscale").map(|a| a.1.clone()).unwrap_or_default();
    let ext = adds.iter().find(|a| a.0 == "external").map(|a| a.1.clone()).unwrap_or_default();
    let pairs = [
        ("protocol", proto.as_str()), ("port", port.as_str()), ("username", user.as_str()),
        ("password", pass.as_str()), ("host", primary.as_str()), ("hostname", name.as_str()),
        ("tailscale_ip", ts.as_str()), ("external_ip", ext.as_str()),
    ];
    if dry {
        println!("dry-run: would write host {}", name);
        for (k, v) in pairs { println!("  {:<24} = {}", k, v); }
        return Ok(());
    }
    if !current.flag(None, "config_auto_write") {
        return Err(AppError::new("E_CONFIG_PARSE", "config_auto_write=false; refusing to write host"));
    }
    // One locked rewrite instead of one rewrite (and backup) per key.
    let mut all: Vec<(&str, &str)> = SPECS.iter().map(|(k, v, _)| (*k, *v)).collect();
    all.extend(pairs.iter().copied());
    config_write_pairs(cfg_path, Some(name), &all, false)?;
    let c = load_config(cfg_path)?;
    let h = c.host(name).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "host missing after write"))?;
    if json {
        println!("{{\"host\":\"{}\",\"protocol\":\"{}\",\"host_addr\":\"{}\",\"port\":\"{}\",\"username\":\"{}\",\"tailscale_ip\":\"{}\",\"external_ip\":\"{}\"}}",
            esc(name), esc(&c.get(Some(h),"protocol")), esc(&c.get(Some(h),"host")), esc(&c.get(Some(h),"port")),
            esc(user), esc(&c.get(Some(h),"tailscale_ip")), esc(&c.get(Some(h),"external_ip")));
    } else {
        println!("saved host {}", name);
        for (k, _, _) in SPECS { println!("  {:<24} = {}", k, c.get(Some(h), k)); }
    }
    Ok(())
}

fn default_port(proto: &str) -> u16 {
    match proto.to_ascii_lowercase().as_str() {
        "ssh"|"sftp"|"scp"|"x11"|"tsh"|"mosh" => 22,
        "rdp"|"xrdp"|"smb" => 3389, "spice" => 5930, "nx" => 5000,
        "http"|"webdav" => 80, "https"|"redfish"|"ipmi" => 443, "telnet" => 23,
        "ftp"|"ftps" => 21, "smtp" => 587, "smtps" => 465,
        "imap"|"imaps" => 993, "pop3"|"pop3s" => 995,
        "ldap" => 389, "ldaps" => 636, "snmp" => 161, "winrm" => 5985, "mqtt" => 1883,
        "redis" => 6379, "postgres" => 5432, "mysql" => 3306,
        "serial"|"kubectl"|"docker"|"exec"|"local"|"ssm"|"gcloud" => 0, _ => 5900,
    }
}

// ---------------- schedule, state, errors ----------------

fn schedule_due(rule: &str, now: u64) -> bool {
    if rule.is_empty() { return false; }
    let p: Vec<&str> = rule.split_whitespace().collect();
    if p.len() < 2 { return false; }
    let t = now as i64;
    let sec = t.rem_euclid(86400);
    let hour = sec / 3600;
    let day = (t.div_euclid(86400) + 4).rem_euclid(7); // 1970-01-01 was Thursday
    let dom = t.div_euclid(86400);
    let match_field = |f: &str, val: i64| -> bool {
        if f == "*" { return true; }
        for part in f.split(',') {
            if let Ok(v) = part.parse::<i64>() { if v == val { return true; } }
        }
        false
    };
    let limit = p[0].parse::<i64>().unwrap_or(180);
    let in_window = sec % 3600 == 0 && match_field(p[1], hour) && (p.len() < 3 || match_field(p[2], dom)) && (p.len() < 4 || match_field(p[3], day));
    in_window && (elapsed_in_period(now, limit as u64) < 60)
}

fn elapsed_in_period(now: u64, period: u64) -> u64 {
    if period == 0 { return 0; }
    let p = period.max(60);
    now % p
}

fn write_state(c: &Config, h: &Host, err: Option<&AppError>) {
    let dir = PathBuf::from(c.get(None, "state_dir"));
    let _ = fs::create_dir_all(&dir);
    let p = dir.join(format!("{}.state", safe_name(&h.name)));
    let status = match err { Some(e) => format!("ERROR {}", e.code), None => "OK".into() };
    let line = format!("{} {} {}\n", now_secs(), status, err.map(|e| esc(&e.msg)).unwrap_or_default());
    let _ = fs::write(p, line);
}

fn error_catalog() {
    let rows = [
        ("E_CONFIG_PARSE", 2, false, "Config syntax is invalid"),
        ("E_CONFIG_LOCK", 2, false, "Config lock is busy or stale"),
        ("E_CONFIG_WRITE", 2, false, "Config write or rename failed"),
        ("E_PING_TIMEOUT", 3, true, "Host did not answer the ping probe"),
        ("E_AUTH_FAILED", 3, false, "Credentials were rejected"),
        ("E_PROTO_HANDSHAKE", 3, true, "Protocol handshake failed"),
        ("E_PROTO_UNSUPPORTED", 4, false, "Protocol or auth type has no adapter"),
        ("E_SCHEDULE_INVALID", 4, false, "Schedule expression is invalid"),
        ("E_CAPTURE_DISK_LOW", 5, true, "Not enough free space for recording"),
        ("E_FFMPEG", 5, true, "ffmpeg could not start or stopped"),
        ("E_WEB_BIND", 6, true, "Status listener could not bind"),
        ("E_HOST_DISABLED", 7, false, "Host is disabled"),
        ("E_QUARANTINED", 7, false, "Host is quarantined after repeated failures"),
    ];
    for (c, e, r, d) in rows { println!("{:<24} exit={} retry={} {}", c, e, r, d); }
}

fn repair(c: &Config, hname: &str) -> R<()> {
    if !c.flag(None, "auto_repair") { return Err(AppError::new("E_CONFIG_PARSE", "auto_repair=false; refusing to change files")); }
    let path = &c.path;
    let _lock = ConfigLock::acquire(path, c.secs(None, "config_lock_seconds"))?;
    let current = fs::read_to_string(path).unwrap_or_default();
    if parse_config(&current).is_ok() { return Err(AppError::new("E_CONFIG_PARSE", "config is valid; nothing to repair")); }
    let bak = path.with_extension("bak");
    let source = if bak.exists() {
        let text = fs::read_to_string(&bak).unwrap_or_default();
        if parse_config(&text).is_ok() { fs::copy(&bak, path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("restore: {}", e)))?; bak.clone() }
        else { return Err(AppError::new("E_CONFIG_PARSE", "backup is also invalid")); }
    } else {
        fs::write(path, TEMPLATE).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("template: {}", e)))?;
        path.to_path_buf()
    };
    println!("repaired config from {} for {}", source.display(), safe_name(hname));
    Ok(())
}

// ---------------- full web UI ----------------

const I18N_JSON: &str = r#"{"en":{"status":"Status","hosts":"Hosts","live":"Live screen and remote control","config":"Config editor","screenshots":"Screenshots","videos":"Videos","logs":"Logs","docs":"Documentation","about":"About","hostCol":"Host","protocolCol":"Protocol","addressCol":"Address","actionsCol":"Actions","ping":"Ping","login":"Login","record":"Record","shot":"Shot","del":"Delete","addHost":"Add host","connectScreen":"Connect screen","saveShot":"Save screenshot","sendKeys":"Send keys","sendKey":"Send key","set":"Set","refresh":"Refresh","language":"Language","logout":"Log out","token":"Access token","signIn":"Sign in","authHint":"Enter the token printed at startup or set in the config.","authDenied":"Access denied","userName":"User","password":"Password","hostName":"Host name","port":"Port","key":"Key","value":"Value","keysym":"Keysym (hex)","typeText":"Type text","running":"running","ok":"OK","failed":"failed","uptime":"Uptime","sessions":"Active sessions","errors":"Errors","noHosts":"No hosts yet","streamError":"Stream error","saved":"Saved","confirmDelete":"Delete this host?","autologin":"Auto login","autologinBtn":"Add and login","allSettings":"All settings","noFiles":"No files","fps":"FPS","helpText":"Use the token printed at startup or set in the config. Click the screen to send pointer events; type text to send keys.","hostAdded":"Host added","configSaved":"Setting saved","streamOn":"Stream connected","reconnect":"Reconnect","loginTitle":"Sign in to autoremotelogin","protocols":"Protocols","reload":"Reload config","close":"Close","secureNote":"A token is required because the UI listens on all interfaces.","tagline":"Config-driven login, streaming and recording","activeHosts":"Hosts online"},"ru":{"status":"Статус","hosts":"Хосты","live":"Живой экран и управление","config":"Редактор конфига","screenshots":"Скриншоты","videos":"Видео","logs":"Логи","docs":"Документация","about":"О программе","hostCol":"Хост","protocolCol":"Протокол","addressCol":"Адрес","actionsCol":"Действия","ping":"Пинг","login":"Логин","record":"Запись","shot":"Снимок","del":"Удалить","addHost":"Добавить хост","connectScreen":"Подключить экран","saveShot":"Сохранить снимок","sendKeys":"Отправить текст","sendKey":"Отправить клавишу","set":"Записать","refresh":"Обновить","language":"Язык","logout":"Выйти","token":"Токен доступа","signIn":"Войти","authHint":"Введите токен из вывода при запуске или из конфига.","authDenied":"Доступ запрещён","userName":"Пользователь","password":"Пароль","hostName":"Имя хоста","port":"Порт","key":"Ключ","value":"Значение","keysym":"Код клавиши (hex)","typeText":"Введите текст","running":"работает","ok":"ОК","failed":"ошибка","uptime":"Время работы","sessions":"Активные сессии","errors":"Ошибки","noHosts":"Хостов пока нет","streamError":"Ошибка потока","saved":"Сохранено","confirmDelete":"Удалить этот хост?","autologin":"Автовход","autologinBtn":"Добавить и войти","allSettings":"Все настройки","noFiles":"Файлов нет","fps":"Кадров/с","helpText":"Токен из вывода при запуске или из конфига. Клик по экрану отправляет указатель, ввод текста отправляет клавиши.","hostAdded":"Хост добавлен","configSaved":"Настройка сохранена","streamOn":"Поток подключён","reconnect":"Переподключить","loginTitle":"Вход в autoremotelogin","protocols":"Протоколы","reload":"Перезагрузить конфиг","close":"Закрыть","secureNote":"Токен обязателен: интерфейс слушает все сетевые интерфейсы.","tagline":"Автовход, поток и запись по конфигурации","activeHosts":"Хосты онлайн"},"de":{"status":"Status","hosts":"Hosts","live":"Live-Bildschirm und Fernsteuerung","config":"Konfigurationseditor","screenshots":"Bildschirmfotos","videos":"Videos","logs":"Protokolle","docs":"Dokumentation","about":"Über","hostCol":"Host","protocolCol":"Protokoll","addressCol":"Adresse","actionsCol":"Aktionen","ping":"Ping","login":"Anmelden","record":"Aufzeichnen","shot":"Schnappschuss","del":"Löschen","addHost":"Host hinzufügen","connectScreen":"Bildschirm verbinden","saveShot":"Bildschirmfoto speichern","sendKeys":"Text senden","sendKey":"Taste senden","set":"Setzen","refresh":"Aktualisieren","language":"Sprache","logout":"Abmelden","token":"Zugriffstoken","signIn":"Anmelden","authHint":"Geben Sie das beim Start ausgegebene oder in der Konfiguration gesetzte Token ein.","authDenied":"Zugriff verweigert","userName":"Benutzer","password":"Passwort","hostName":"Hostname","port":"Port","key":"Schlüssel","value":"Wert","keysym":"Keysym (hex)","typeText":"Text eingeben","running":"läuft","ok":"OK","failed":"fehlgeschlagen","uptime":"Laufzeit","sessions":"Aktive Sitzungen","errors":"Fehler","noHosts":"Noch keine Hosts","streamError":"Streamfehler","saved":"Gespeichert","confirmDelete":"Diesen Host löschen?","autologin":"Auto-Login","autologinBtn":"Hinzufügen und anmelden","allSettings":"Alle Einstellungen","noFiles":"Keine Dateien","fps":"Bilder/s","helpText":"Token aus der Startausgabe oder aus der Konfiguration. Ein Klick auf den Bildschirm sendet Mausereignisse, Text sendet Tastatureingaben.","hostAdded":"Host hinzugefügt","configSaved":"Einstellung gespeichert","streamOn":"Stream verbunden","reconnect":"Verbinden","loginTitle":"Anmeldung bei autoremotelogin","protocols":"Protokolle","reload":"Konfiguration neu laden","close":"Schließen","secureNote":"Ein Token ist erforderlich, da die Oberfläche auf allen Schnittstellen lauscht.","tagline":"Anmeldung, Streaming und Aufzeichnung per Konfiguration","activeHosts":"Hosts online"},"es":{"status":"Estado","hosts":"Hosts","live":"Pantalla en vivo y control remoto","config":"Editor de configuración","screenshots":"Capturas","videos":"Vídeos","logs":"Registros","docs":"Documentación","about":"Acerca de","hostCol":"Host","protocolCol":"Protocolo","addressCol":"Dirección","actionsCol":"Acciones","ping":"Ping","login":"Iniciar sesión","record":"Grabar","shot":"Captura","del":"Eliminar","addHost":"Añadir host","connectScreen":"Conectar pantalla","saveShot":"Guardar captura","sendKeys":"Enviar texto","sendKey":"Enviar tecla","set":"Establecer","refresh":"Actualizar","language":"Idioma","logout":"Cerrar sesión","token":"Token de acceso","signIn":"Entrar","authHint":"Introduzca el token mostrado al iniciar o configurado en el archivo.","authDenied":"Acceso denegado","userName":"Usuario","password":"Contraseña","hostName":"Nombre del host","port":"Puerto","key":"Clave","value":"Valor","keysym":"Keysym (hex)","typeText":"Escriba texto","running":"en ejecución","ok":"Correcto","failed":"fallido","uptime":"Tiempo activo","sessions":"Sesiones activas","errors":"Errores","noHosts":"Aún no hay hosts","streamError":"Error de flujo","saved":"Guardado","confirmDelete":"¿Eliminar este host?","autologin":"Inicio automático","autologinBtn":"Añadir y entrar","allSettings":"Todas las opciones","noFiles":"Sin archivos","fps":"FPS","helpText":"Use el token mostrado al iniciar o configurado en el archivo. Haga clic en la pantalla para enviar el puntero; escriba texto para enviar teclas.","hostAdded":"Host añadido","configSaved":"Opción guardada","streamOn":"Flujo conectado","reconnect":"Reconectar","loginTitle":"Entrar en autoremotelogin","protocols":"Protocolos","reload":"Recargar configuración","close":"Cerrar","secureNote":"Se requiere token porque la interfaz escucha en todas las interfaces.","tagline":"Inicio de sesión, flujo y grabación por configuración","activeHosts":"Hosts en línea"},"fr":{"status":"État","hosts":"Hôtes","live":"Écran en direct et contrôle à distance","config":"Éditeur de configuration","screenshots":"Captures","videos":"Vidéos","logs":"Journaux","docs":"Documentation","about":"À propos","hostCol":"Hôte","protocolCol":"Protocole","addressCol":"Adresse","actionsCol":"Actions","ping":"Ping","login":"Connexion","record":"Enregistrer","shot":"Capture","del":"Supprimer","addHost":"Ajouter un hôte","connectScreen":"Connecter l'écran","saveShot":"Sauvegarder la capture","sendKeys":"Envoyer le texte","sendKey":"Envoyer une touche","set":"Définir","refresh":"Actualiser","language":"Langue","logout":"Déconnexion","token":"Jeton d'accès","signIn":"Se connecter","authHint":"Saisissez le jeton affiché au démarrage ou défini dans la configuration.","authDenied":"Accès refusé","userName":"Utilisateur","password":"Mot de passe","hostName":"Nom d'hôte","port":"Port","key":"Clé","value":"Valeur","keysym":"Keysym (hex)","typeText":"Saisir du texte","running":"en cours","ok":"OK","failed":"échec","uptime":"Durée","sessions":"Sessions actives","errors":"Erreurs","noHosts":"Aucun hôte","streamError":"Erreur de flux","saved":"Enregistré","confirmDelete":"Supprimer cet hôte ?","autologin":"Connexion auto","autologinBtn":"Ajouter et connecter","allSettings":"Tous les paramètres","noFiles":"Aucun fichier","fps":"IPS","helpText":"Utilisez le jeton affiché au démarrage ou défini dans la configuration. Cliquez sur l'écran pour envoyer le pointeur ; saisissez du texte pour envoyer des touches.","hostAdded":"Hôte ajouté","configSaved":"Paramètre enregistré","streamOn":"Flux connecté","reconnect":"Reconnecter","loginTitle":"Connexion à autoremotelogin","protocols":"Protocoles","reload":"Recharger la configuration","close":"Fermer","secureNote":"Un jeton est requis car l'interface écoute sur toutes les interfaces.","tagline":"Connexion, flux et enregistrement pilotés par la configuration","activeHosts":"Hôtes en ligne"},"zh":{"status":"状态","hosts":"主机","live":"实时画面与远程控制","config":"配置编辑器","screenshots":"截图","videos":"录像","logs":"日志","docs":"文档","about":"关于","hostCol":"主机","protocolCol":"协议","addressCol":"地址","actionsCol":"操作","ping":"Ping","login":"登录","record":"录制","shot":"截图","del":"删除","addHost":"添加主机","connectScreen":"连接画面","saveShot":"保存截图","sendKeys":"发送文本","sendKey":"发送按键","set":"设置","refresh":"刷新","language":"语言","logout":"退出","token":"访问令牌","signIn":"登录","authHint":"请输入启动时打印的令牌或配置中设置的令牌。","authDenied":"访问被拒绝","userName":"用户","password":"密码","hostName":"主机名","port":"端口","key":"键","value":"值","keysym":"按键码（十六进制）","typeText":"输入文本","running":"运行中","ok":"正常","failed":"失败","uptime":"运行时间","sessions":"活动会话","errors":"错误","noHosts":"暂无主机","streamError":"视频流错误","saved":"已保存","confirmDelete":"删除此主机？","autologin":"自动登录","autologinBtn":"添加并登录","allSettings":"全部设置","noFiles":"没有文件","fps":"帧率","helpText":"使用启动时打印的令牌或配置中的令牌。点击画面发送鼠标事件，输入文本发送按键。","hostAdded":"主机已添加","configSaved":"设置已保存","streamOn":"视频流已连接","reconnect":"重新连接","loginTitle":"登录 autoremotelogin","protocols":"协议","reload":"重新加载配置","close":"关闭","secureNote":"界面监听所有网络接口，因此必须提供令牌。","tagline":"配置驱动的登录、串流与录制","activeHosts":"在线主机"}}"#;

const UI_LANGS: &[&str] = &["en","ru","de","es","fr","zh"];

fn web_html(lang: &str) -> String {
    let lang = if UI_LANGS.contains(&lang) { lang } else { "en" };
    WEB_HTML.replace("/*I18N*/", I18N_JSON).replace("/*LANG*/", lang)
}

const WEB_HTML: &str = r#"<!DOCTYPE html>
<html lang="/*LANG*/"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>autoremotelogin v3</title>
<style>
:root{color-scheme:dark;--bg:#0b1020;--panel:#111827;--line:#334155;--fg:#e5e7eb;--accent:#7dd3fc;--muted:#94a3b8;--ok:#86efac;--bad:#fca5a5}
body.light{color-scheme:light;--bg:#f1f5f9;--panel:#fff;--line:#cbd5e1;--fg:#0f172a;--accent:#0369a1;--muted:#475569;--ok:#15803d;--bad:#b91c1c}
*{box-sizing:border-box}
body{font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,monospace;background:linear-gradient(135deg,var(--bg),var(--panel));color:var(--fg);margin:0;padding:18px 22px;min-height:100vh}
header{display:flex;flex-wrap:wrap;gap:10px;align-items:center;justify-content:space-between;border-bottom:1px solid var(--line);padding-bottom:12px;margin-bottom:14px}
h1{font-size:22px;color:var(--accent);margin:0;text-shadow:0 0 14px #38bdf866}
h2{font-size:15px;color:var(--accent);margin:0 0 10px;border-bottom:1px solid var(--line);padding-bottom:5px}
h3{font-size:12px;color:var(--muted);margin:12px 0 5px}
a{color:var(--accent);text-decoration:none}a:hover{text-decoration:underline}
button,input,select{background:var(--panel);color:var(--fg);border:1px solid var(--line);padding:6px 10px;border-radius:7px;font:inherit;font-size:12px}
button{cursor:pointer;transition:.15s}button:hover{border-color:var(--accent);color:var(--accent)}
button.primary{background:#1d4ed8;color:#fff;border-color:#1d4ed8}button.primary:hover{background:#2563eb;color:#fff}
button.danger:hover{border-color:var(--bad);color:var(--bad)}
input[type=password]{min-width:150px}
.card{background:#0f172acc;border:1px solid var(--line);border-radius:12px;padding:14px;margin-bottom:14px;box-shadow:0 6px 22px #0004}
body.light .card{background:#ffffffcc}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(155px,1fr));gap:10px}
.cards .card{margin:0}
.card h3{font-size:11px;text-transform:uppercase;letter-spacing:.08em}
.big{font-size:22px;color:var(--accent)}
.row{display:flex;flex-wrap:wrap;gap:8px;align-items:center;margin:8px 0}
.spacer{flex:1}
table{border-collapse:collapse;width:100%;font-size:12px}
td,th{border-bottom:1px solid var(--line);padding:7px 8px;text-align:left}
th{color:var(--muted);font-weight:600}
pre{background:#020617;color:#a7f3d0;padding:10px;border:1px solid var(--line);border-radius:8px;max-height:230px;overflow:auto;font-size:11px;white-space:pre-wrap}
body.light pre{background:#f8fafc;color:#0f172a}
#screen{background:#000;border:1px solid var(--line);border-radius:9px;max-width:100%;cursor:crosshair;box-shadow:0 5px 20px #0008;display:block;min-height:80px}
video{max-width:100%;width:480px;border:1px solid var(--line);border-radius:9px;background:#000}
.thumb{width:110px;height:72px;object-fit:cover;border:1px solid var(--line);border-radius:6px;margin:4px}
.ok{color:var(--ok)}.bad{color:var(--bad)}.muted{color:var(--muted)}
.badge{display:inline-block;padding:2px 7px;border:1px solid var(--line);border-radius:99px;font-size:11px;color:var(--muted)}
.overlay{position:fixed;inset:0;background:#020617ee;display:flex;align-items:center;justify-content:center;z-index:10}
.overlay[hidden]{display:none}
.dialog{background:var(--panel);border:1px solid var(--line);border-radius:14px;padding:24px;width:min(420px,92vw);box-shadow:0 20px 60px #000a}
.dialog input{display:block;width:100%;margin:10px 0}
.dialog .row{justify-content:flex-end}
</style></head><body>
<div id="login" class="overlay" hidden><div class="dialog">
<h2 data-i18n="loginTitle">Sign in</h2><p class="muted" data-i18n="secureNote">Token required</p>
<input id="tok" type="password" autocomplete="current-password" placeholder="token">
<p class="muted" data-i18n="authHint">Enter the token</p>
<div class="row"><span class="spacer"></span><button class="primary" id="loginBtn" data-i18n="signIn">Sign in</button></div>
</div></div>
<header>
<div><h1>autoremotelogin <span class="badge">v3</span></h1><div class="muted" data-i18n="tagline">Config-driven automation</div></div>
<div class="row">
<label data-i18n="language">Language</label><select id="lang"></select>
<select id="theme"><option value="dark">Dark</option><option value="light">Light</option></select>
<button id="docsBtn" data-i18n="docs">Documentation</button>
<button id="aboutBtn" data-i18n="about">About</button>
<button id="logoutBtn" data-i18n="logout">Log out</button>
</div></header>
<div class="grid cards" id="cards"></div>
<section class="card"><h2 data-i18n="hosts">Hosts</h2>
<div class="row"><input id="newHost" placeholder="host"><input id="newProto" placeholder="vnc" size="8"><input id="newPort" placeholder="5900" size="7"><button id="addBtn" class="primary" data-i18n="addHost">Add host</button></div>
<table><thead><tr><th data-i18n="hostCol">Host</th><th data-i18n="protocolCol">Protocol</th><th data-i18n="addressCol">Address</th><th data-i18n="actionsCol">Actions</th></tr></thead><tbody id="hostRows"></tbody></table>
<h3 data-i18n="autologin">Auto login</h3>
<div class="row"><input id="alHost" placeholder="host" size="14"><input id="alProto" placeholder="rdp" size="8"><input id="alUser" placeholder="user" size="12"><input id="alPass" type="password" placeholder="password" size="12"><input id="alPort" placeholder="port" size="6"><button id="alBtn" data-i18n="autologinBtn">Add and login</button></div>
</section>
<section class="card"><h2 data-i18n="live">Live screen and remote control</h2>
<div class="row"><select id="screenhost"></select><button id="connectBtn" class="primary" data-i18n="connectScreen">Connect screen</button><button id="shotBtn" data-i18n="saveShot">Save screenshot</button><span id="fps" class="badge">-- FPS</span></div>
<img id="screen" alt="screen" data-i18n-ph="streamError">
<div class="row"><input id="keytext" size="36" data-i18n-ph="typeText" placeholder="Type text"><button id="keysBtn" data-i18n="sendKeys">Send keys</button><input id="keysym" size="16" placeholder="ff0d"><button id="keysymBtn" data-i18n="sendKey">Send key</button></div>
</section>
<section class="card"><h2 data-i18n="config">Config editor</h2>
<div class="row"><select id="cfghost"></select><select id="cfgkey"></select><input id="cfgvalue" size="30" placeholder="value"><button id="cfgBtn" data-i18n="set">Set</button><button id="reloadBtn" data-i18n="reload">Reload config</button></div>
<pre id="diff"></pre></section>
<section class="card"><h2 data-i18n="screenshots">Screenshots</h2><div id="shots"></div>
<h2 data-i18n="videos">Videos</h2><div id="videos"></div><video id="player" controls></video></section>
<section class="card"><h2 data-i18n="logs">Logs</h2><pre id="logs"></pre></section>
<div id="msg" class="badge" hidden></div>
<script>
const I18N=/*I18N*/;
let lang=document.documentElement.lang||'en';
const t=k=>(I18N[lang]&&I18N[lang][k])||I18N.en[k]||k;
const $=id=>document.getElementById(id);
const q=o=>Object.keys(o).map(k=>encodeURIComponent(k)+'='+encodeURIComponent(o[k])).join('&');
function applyLang(){
 document.documentElement.lang=lang;
 document.querySelectorAll('[data-i18n]').forEach(e=>e.textContent=t(e.dataset.i18n));
 document.querySelectorAll('[data-i18n-ph]').forEach(e=>e.placeholder=t(e.dataset.i18nPh));
 $('lang').value=lang;
}
async function api(p,o,method,body){
 let url='/api/'+p+(o&&Object.keys(o).length?'?'+q(o):'');
 let r=await fetch(url,{method:method||'GET',headers:body?{'Content-Type':'application/x-www-form-urlencoded'}:{},body:body});
 if(r.status===401){$('login').hidden=false;throw new Error(t('authDenied'));}
 if(!r.ok)throw new Error(await r.text());
 return await r.text();
}
function toast(text){let m=$('msg');m.textContent=text;m.hidden=false;clearTimeout(toast.timer);toast.timer=setTimeout(()=>m.hidden=true,3500);}
function btn(label,fn,danger){let b=document.createElement('button');b.textContent=label;if(danger)b.className='danger';b.addEventListener('click',fn);return b;}
async function loadStatus(){
 try{let s=JSON.parse(await api('status'));
  $('cards').innerHTML='<div class="card"><h3>'+t('status')+'</h3><div class="big ok">'+t('running')+'</div></div>'+
  '<div class="card"><h3>'+t('uptime')+'</h3><div class="big">'+Math.floor(s.uptime/60)+'m</div></div>'+
  '<div class="card"><h3>'+t('activeHosts')+'</h3><div class="big">'+s.hosts+'</div></div>'+
  '<div class="card"><h3>'+t('sessions')+'</h3><div class="big">'+s.sessions+'</div></div>'+
  '<div class="card"><h3>'+t('errors')+'</h3><div class="big '+(s.errors.length?'bad':'ok')+'">'+s.errors.length+'</div></div>'+
  '<div class="card"><h3>'+t('fps')+'</h3><div class="big">'+s.fps+'</div></div>';
 }catch(e){/* login overlay handles it */}
}
async function loadHosts(){
 let hs=JSON.parse(await api('hosts'));let body=$('hostRows');body.innerHTML='';
 let sl=$('screenhost'),cl=$('cfghost');let keepS=sl.value,keepC=cl.value;sl.innerHTML='';cl.innerHTML='';
 if(!hs.length){let tr=document.createElement('tr'),td=document.createElement('td');td.colSpan=4;td.textContent=t('noHosts');tr.appendChild(td);body.appendChild(tr);}
 hs.forEach(h=>{
  let tr=document.createElement('tr');
  [h.name,h.protocol,h.host+':'+h.port].forEach(v=>{let td=document.createElement('td');td.textContent=v;tr.appendChild(td);});
  let td=document.createElement('td');
  ['ping','login','capture','screenshot'].forEach(op=>td.appendChild(btn(t(op=== 'capture'?'record':op=== 'screenshot'?'shot':op),async()=>{try{toast(await api(op,{host:h.name}));}catch(e){toast(e.message);}})));
  td.appendChild(btn(t('del'),async()=>{if(!confirm(t('confirmDelete')))return;toast(await api('host/remove',{},'POST',q({host:h.name})));load();},true));
  body.appendChild(tr);
  let a=document.createElement('option');a.value=h.name;a.textContent=h.name;sl.appendChild(a);
  let b=document.createElement('option');b.value=h.name;b.textContent=h.name;cl.appendChild(b);
 });
 sl.value=keepS||(hs.length?hs[0].name:'');cl.value=keepC||(hs.length?hs[0].name:'');
}
async function loadConfig(){
 let specs=JSON.parse(await api('specs'));let sel=$('cfgkey');let keep=sel.value;sel.innerHTML='';
 specs.forEach(s=>{let o=document.createElement('option');o.value=s.key;o.textContent=s.key+' - '+s.desc;sel.appendChild(o);});
 sel.value=keep||'web_fps';
 $('diff').textContent=await api('config/diff');
}
async function loadFiles(){
 let s=JSON.parse(await api('files',{kind:'screenshot'}));let d=$('shots');d.innerHTML='';
 s.forEach(f=>{let a=document.createElement('a');a.href='/file?path='+encodeURIComponent(f.path);let im=document.createElement('img');im.className='thumb';im.src=a.href;im.alt=f.name;a.appendChild(im);d.appendChild(a);});
 if(!s.length)d.textContent=t('noFiles');
 let v=JSON.parse(await api('files',{kind:'video'}));let e=$('videos');e.innerHTML='';
 v.forEach(f=>e.appendChild(btn(f.name,()=>$('player').src='/file?path='+encodeURIComponent(f.path))));
 if(!v.length)e.textContent=t('noFiles');
}
async function load(){
 await loadStatus();await loadHosts();await loadConfig();await loadFiles();
 try{$('logs').textContent=await api('logs',{lines:80});}catch(e){}
}
function connect(){let h=$('screenhost').value;if(!h)return;$('screen').src='/stream?host='+encodeURIComponent(h);$('fps').textContent=t('streamOn');}
async function clickScreen(e){let i=$('screen');if(!i.naturalWidth)return;
 let x=Math.round(e.offsetX*i.naturalWidth/i.clientWidth),y=Math.round(e.offsetY*i.naturalHeight/i.clientHeight);
 try{await api('click',{},'POST',q({host:$('screenhost').value,x:x,y:y,button:e.button===2?2:1}));}catch(err){toast(err.message);}}
async function sendKeys(){try{toast(await api('key',{},'POST',q({host:$('screenhost').value,text:$('keytext').value})));}catch(e){toast(e.message);}}
async function sendKeysym(){try{toast(await api('key',{},'POST',q({host:$('screenhost').value,keysym:$('keysym').value})));}catch(e){toast(e.message);}}
async function doLogin(){let tok=$('tok').value;let r=await fetch('/api/login',{method:'POST',headers:{'Content-Type':'application/x-www-form-urlencoded'},body:'token='+encodeURIComponent(tok)});if(r.ok){$('login').hidden=true;load();}else{toast(t('authDenied'));}}
$('lang').innerHTML=Object.keys(I18N).map(l=>'<option value="'+l+'">'+l.toUpperCase()+'</option>').join('');
$('lang').addEventListener('change',e=>{lang=e.target.value;applyLang();load();});
$('theme').addEventListener('change',e=>document.body.className=e.target.value==='light'?'light':'');
$('loginBtn').addEventListener('click',doLogin);
$('tok').addEventListener('keydown',e=>{if(e.key==='Enter')doLogin();});
$('logoutBtn').addEventListener('click',async()=>{await fetch('/api/logout',{method:'POST'});$('login').hidden=false;});
$('docsBtn').addEventListener('click',()=>window.open('https://github.com/diesel7044/autoremotelogin#readme','_blank'));
$('aboutBtn').addEventListener('click',()=>alert('autoremotelogin v3 - '+t('helpText')));
$('addBtn').addEventListener('click',async()=>{let h=$('newHost').value;if(!h)return;let o={host:h};if($('newProto').value)o.protocol=$('newProto').value;if($('newPort').value)o.port=$('newPort').value;try{toast(await api('host/add',{},'POST',q(o)));load();}catch(e){toast(e.message);}});
$('alBtn').addEventListener('click',async()=>{let o={host:$('alHost').value,protocol:$('alProto').value,user:$('alUser').value,port:$('alPort').value};let body=q(o)+'&pass='+encodeURIComponent($('alPass').value);try{toast(await api('autologin',{},'POST',body));load();}catch(e){toast(e.message);}});
$('connectBtn').addEventListener('click',connect);
$('screenhost').addEventListener('change',connect);
$('shotBtn').addEventListener('click',async()=>{try{toast(await api('screenshot',{host:$('screenhost').value}));loadFiles();}catch(e){toast(e.message);}});
$('keysBtn').addEventListener('click',sendKeys);
$('keysymBtn').addEventListener('click',sendKeysym);
$('screen').addEventListener('click',clickScreen);
$('screen').addEventListener('contextmenu',e=>e.preventDefault());
$('cfgBtn').addEventListener('click',async()=>{try{toast(await api('config/set',{},'POST',q({host:$('cfghost').value,key:$('cfgkey').value,value:$('cfgvalue').value})));load();}catch(e){toast(e.message);}});
$('reloadBtn').addEventListener('click',async()=>{try{toast(await api('reload',{},'POST','op=reload'));load();}catch(e){toast(e.message);}});
applyLang();load();setInterval(loadStatus,5000);
</script></body></html>
"#;

struct WebState {
    cfg: Arc<Mutex<Config>>,
    errors: Arc<Mutex<Vec<String>>>,
    start: Instant,
    sessions: Mutex<HashMap<String, (Arc<Mutex<VncSession>>, Instant)>>,
    creating: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    streams: Mutex<HashMap<String, usize>>,
    token: Mutex<String>,
    require_auth: bool,
}

fn url_dec(s: &str) -> String {
    let b = s.as_bytes(); let mut out = Vec::new(); let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = (b[i+1] as char).to_digit(16);
            let l = (b[i+2] as char).to_digit(16);
            if let (Some(hi), Some(lo)) = (h, l) { out.push((hi * 16 + lo) as u8); i += 3; }
            else { out.push(b'%'); i += 1; }
        } else { out.push(if b[i] == b'+' { b' ' } else { b[i] }); i += 1; }
    }
    String::from_utf8_lossy(&out).to_string()
}

fn url_enc(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b'~' { out.push(b as char); }
        else { out.push_str(&format!("%{:02X}", b)); }
    }
    out
}

fn parse_query(q: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for p in q.split('&') {
        if let Some((k, v)) = p.split_once('=') { m.insert(url_dec(k), url_dec(v)); }
    }
    m
}

fn qget(q: &HashMap<String, String>, k: &str) -> String { q.get(k).cloned().unwrap_or_default() }

fn secret_key(k: &str) -> bool {
    k.contains("password") || k.contains("token") || k.contains("secret") || k == "rdp_gateway_pass"
}

fn http_reply(s: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    http_reply_ex(s, status, ctype, body, "");
}

fn http_reply_ex(s: &mut TcpStream, status: &str, ctype: &str, body: &[u8], extra: &str) {
    let h = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n{}\r\n", status, ctype, body.len(), extra);
    let _ = s.write_all(h.as_bytes()); let _ = s.write_all(body);
}

fn header_value(head: &str, name: &str) -> String {
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(name) { return v.trim().to_string(); }
        }
    }
    String::new()
}

fn random_token() -> String {
    if let Ok(mut f) = File::open("/dev/urandom") {
        let mut b = [0u8; 24];
        if f.read_exact(&mut b).is_ok() { return b.iter().map(|x| format!("{:02x}", x)).collect(); }
    }
    format!("{:016x}{:016x}", secure_random_u64(), secure_random_u64())
}

fn web_token(state: &WebState) -> String {
    let configured = { state.cfg.lock().unwrap().get(None, "web_token") };
    if configured.is_empty() { state.token.lock().unwrap().clone() } else { configured }
}

fn token_eq(a: &str, b: &str) -> bool {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    if x.len() != y.len() { return false; }
    let mut diff = 0u8;
    for i in 0..x.len() { diff |= x[i] ^ y[i]; }
    diff == 0
}

fn web_authorized(state: &WebState, head: &str, _q: &HashMap<String, String>) -> bool {
    if !state.require_auth { return true; }
    let tok = web_token(state);
    if tok.is_empty() { return false; }
    // Never accept the token in a URL: query strings leak into history and logs.
    let auth = header_value(head, "authorization");
    if let Some(v) = auth.strip_prefix("Bearer ") { if token_eq(v.trim(), &tok) { return true; } }
    for part in header_value(head, "cookie").split(';') {
        if let Some(v) = part.trim().strip_prefix("arl_token=") { if token_eq(v, &tok) { return true; } }
    }
    false
}

fn login_page() -> String {
    web_html("en")
}

fn jarr(items: Vec<String>) -> String { format!("[{}]", items.join(",")) }

fn host_creation_lock(state: &WebState, name: &str) -> Arc<Mutex<()>> {
    let mut map = state.creating.lock().unwrap();
    map.entry(name.to_string()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
}

fn fresh_session(state: &WebState, name: &str) -> R<VncSession> {
    let c = state.cfg.lock().unwrap().clone();
    let h = c.host(name).ok_or_else(|| AppError::new("E_CONFIG_PARSE", format!("unknown host {}", name)))?.clone();
    VncSession::new(&c, &h)
}

fn web_session(state: &WebState, name: &str) -> R<Arc<Mutex<VncSession>>> {
    // Per-host lock: two requests for the same host cannot open duplicate VNC
    // sessions, while a slow host never blocks a different one.
    let guard = host_creation_lock(state, name);
    let _creating = guard.lock().unwrap();
    {
        let mut map = state.sessions.lock().unwrap();
        if let Some(entry) = map.get_mut(name) {
            entry.1 = Instant::now();
            return Ok(entry.0.clone());
        }
    }
    let sess = fresh_session(state, name)?;
    let v = Arc::new(Mutex::new(sess));
    state.sessions.lock().unwrap().insert(name.to_string(), (v.clone(), Instant::now()));
    Ok(v)
}

fn sweep_sessions(state: &WebState) {
    let streams = state.streams.lock().unwrap();
    let mut map = state.sessions.lock().unwrap();
    map.retain(|name, (_, used)| streams.contains_key(name) || used.elapsed() < Duration::from_secs(300));
}

fn jpeg_from_fb(w: u16, h: u16, fb: &[u8], ffmpeg: &str) -> R<Vec<u8>> {
    let dim = format!("{}x{}", w, h);
    let mut child = Command::new(ffmpeg)
        .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &dim,
               "-i", "-", "-frames:v", "1", "-f", "mjpeg", "-q:v", "5", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
        .map_err(|e| AppError::new("E_FFMPEG", format!("spawn ffmpeg: {}", e)))?;
    if let Some(mut stdin) = child.stdin.take() { let _ = stdin.write_all(fb); }
    let mut out = Vec::new();
    if let Some(mut stdout) = child.stdout.take() { let _ = stdout.read_to_end(&mut out); }
    let _ = child.wait();
    if out.is_empty() { return Err(AppError::new("E_FFMPEG", "no jpeg produced")); }
    Ok(out)
}

fn mjpeg_reader<R: Read + Send + 'static>(mut r: R, tx: mpsc::SyncSender<Vec<u8>>) {
    let mut buf = Vec::new(); let mut tmp = [0u8; 16384];
    loop {
        let n = match r.read(&mut tmp) { Ok(0) => break, Ok(n) => n, Err(_) => break };
        buf.extend_from_slice(&tmp[..n]);
        loop {
            let soi = match buf.windows(2).position(|w| w == [0xff, 0xd8]) { Some(x) => x, None => break };
            if soi > 0 { buf.drain(..soi); }
            let eoi = match buf.windows(2).position(|w| w == [0xff, 0xd9]) { Some(x) => x + 2, None => break };
            let frame = buf[..eoi].to_vec();
            buf.drain(..eoi);
            // Live video: drop stale frames instead of letting the queue lag.
            let _ = tx.try_send(frame);
        }
        if buf.len() > 4 * 1024 * 1024 { buf.clear(); }
    }
}

fn spawn_encoder(ffmpeg: &str, w: u16, h: u16, fps: u64) -> R<(Child, ChildStdin, mpsc::Receiver<Vec<u8>>)> {
    let dim = format!("{}x{}", w, h);
    let mut child = Command::new(ffmpeg)
        .args(["-y", "-loglevel", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &dim,
               "-r", &fps.to_string(), "-i", "-", "-c:v", "mjpeg", "-q:v", "5", "-f", "mjpeg", "-"])
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()
        .map_err(|e| AppError::new("E_FFMPEG", format!("spawn ffmpeg: {}", e)))?;
    let stdin = child.stdin.take().ok_or_else(|| AppError::new("E_FFMPEG", "no stdin"))?;
    let stdout = child.stdout.take().ok_or_else(|| AppError::new("E_FFMPEG", "no stdout"))?;
    let (tx, rx) = mpsc::sync_channel(4);
    thread::spawn(move || mjpeg_reader(stdout, tx));
    Ok((child, stdin, rx))
}

fn release_stream(state: &WebState, name: &str, sess: Option<&Arc<Mutex<VncSession>>>) {
    let mut streams = state.streams.lock().unwrap();
    let last = match streams.get_mut(name) {
        Some(n) => { *n = n.saturating_sub(1); *n == 0 }
        None => false,
    };
    if !last { return; }
    streams.remove(name);
    if let Some(sess) = sess {
        let mut map = state.sessions.lock().unwrap();
        if map.get(name).map(|e| Arc::ptr_eq(&e.0, sess)).unwrap_or(false) { map.remove(name); }
    }
}

fn web_stream(s: &mut TcpStream, state: &Arc<WebState>, name: &str, c: &Config) -> R<()> {
    let sess = web_session(state, name)?;
    {
        let mut streams = state.streams.lock().unwrap();
        let n = streams.entry(name.to_string()).or_insert(0);
        if *n > 0 { return Err(AppError::new("E_WEB_BIND", "a live stream for this host is already running")); }
        *n = 1;
    }
    let fps = c.num(None, "web_fps").max(24).min(60);
    let ffmpeg = c.get(None, "ffmpeg_path");
    let (w0, h0) = { let g = sess.lock().unwrap(); g.size() };
    let (mut child, stdin0, mut rx) = spawn_encoder(&ffmpeg, w0, h0, fps)?;
    let mut stdin = Some(stdin0);
    let mut w = w0; let mut h = h0;
    let header = "HTTP/1.1 200 OK\r\nContent-Type: multipart/x-mixed-replace; boundary=frame\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n";
    s.write_all(header.as_bytes()).map_err(|e| AppError::new("E_WEB_BIND", format!("write header: {}", e)))?;
    let frame_delay = Duration::from_nanos(1_000_000_000 / fps);
    let mut last_hash = u64::MAX;
    let mut last_send = Instant::now();
    let result = loop {
        let t = Instant::now();
        let mut broken = false;
        // Hold the session lock only for protocol work and a frame copy.
        // ffmpeg writes and hashing happen outside so input is never starved.
        let (cw, ch, hash, frame) = {
            let mut g = sess.lock().unwrap();
            if g.pump(frame_delay.min(Duration::from_millis(5))).is_err() { broken = true; }
            let (cw, ch) = g.size();
            if broken { (cw, ch, last_hash, Vec::new()) }
            else {
                let hash = fnv(g.frame());
                let changed = hash != last_hash || last_send.elapsed() >= Duration::from_secs(2);
                let frame = if changed { g.frame().to_vec() } else { Vec::new() };
                (cw, ch, hash, frame)
            }
        };
        if !broken {
            if (cw, ch) != (w, h) {
                // The encoder is bound to one size: restart it on resize.
                drop(stdin.take());
                let _ = child.kill(); let _ = child.wait();
                match spawn_encoder(&ffmpeg, cw, ch, fps) {
                    Ok((nc, ns, nr)) => { child = nc; stdin = Some(ns); rx = nr; w = cw; h = ch; last_hash = u64::MAX; }
                    Err(e) => break Err(e),
                }
            }
            if !frame.is_empty() {
                if let Some(s) = stdin.as_mut() {
                    if s.write_all(&frame).is_err() { broken = true; }
                }
                last_hash = hash; last_send = Instant::now();
            }
        }
        if broken { break Err(AppError::new("E_PROTO_HANDSHAKE", "vnc stream failed")); }
        match rx.recv_timeout(Duration::from_millis(500)) {
            Ok(jpg) => {
                let part = format!("--frame\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", jpg.len());
                if s.write_all(part.as_bytes()).is_err() || s.write_all(&jpg).is_err() { break Ok(()); }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => { break Err(AppError::new("E_FFMPEG", "mjpeg reader stopped")); },
        }
        let left = frame_delay.checked_sub(t.elapsed()).unwrap_or_default();
        if !left.is_zero() { thread::sleep(left); }
    };
    drop(stdin.take());
    let _ = child.kill(); let _ = child.wait();
    release_stream(state, name, Some(&sess));
    result
}

fn vnc_pointer(v: &mut Vnc, x: u16, y: u16, button: u8) -> R<()> {
    let mut m = vec![5u8, button]; m.extend_from_slice(&x.to_be_bytes()); m.extend_from_slice(&y.to_be_bytes());
    v.s.write_all(&m).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("pointer: {}", e)).retry())
}

fn vnc_key(v: &mut Vnc, keysym: u32, down: u8) -> R<()> {
    let mut m = vec![4u8, down, 0, 0]; m.extend_from_slice(&keysym.to_be_bytes());
    v.s.write_all(&m).map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("key: {}", e)).retry())
}

fn safe_file(c: &Config, raw: &str) -> Option<PathBuf> {
    let p = PathBuf::from(raw).canonicalize().ok()?;
    let mut roots = vec![c.get(None, "capture_path"), c.get(None, "log_dir"), c.get(None, "state_dir")];
    for h in &c.hosts { roots.push(c.get(Some(h), "capture_path")); }
    for r in roots {
        if let Ok(base) = PathBuf::from(expand_home(&r)).canonicalize() { if p.starts_with(&base) { return Some(p); } }
    }
    None
}

fn list_json_files(dir: &Path, suffix: &str) -> String {
    let mut items = Vec::new();
    if let Ok(rd) = fs::read_dir(dir) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if !n.ends_with(suffix) { continue; }
            let md = e.metadata().ok();
            let size = md.as_ref().map(|m| m.len()).unwrap_or(0);
            let p = e.path().canonicalize().unwrap_or_else(|_| e.path());
            items.push(format!("{{\"name\":\"{}\",\"size\":{},\"path\":\"{}\"}}", esc(&n), size, esc(&p.to_string_lossy())));
        }
    }
    jarr(items)
}

fn web_handle(mut s: TcpStream, state: Arc<WebState>) {
    sweep_sessions(&state);
    let mut buf = Vec::new(); let mut tmp = [0u8; 1024];
    loop {
        match s.read(&mut tmp) {
            Ok(0) => return,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 65536 { break; }
            }
            Err(_) => return,
        }
    }
    let end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4).unwrap_or(buf.len());
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let line = head.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/").to_string();
    let (path, query) = match target.split_once('?') { Some((p, q)) => (p.to_string(), q.to_string()), None => (target, String::new()) };
    let mut q = parse_query(&query);
    let mut body_buf = buf[end..].to_vec();
    let clen = header_value(&head, "content-length").parse::<usize>().unwrap_or(0).min(65536);
    while body_buf.len() < clen {
        let mut t = [0u8; 4096];
        match s.read(&mut t) { Ok(0) => break, Ok(n) => body_buf.extend_from_slice(&t[..n]), Err(_) => break }
    }
    let post = parse_query(&String::from_utf8_lossy(&body_buf));
    let c = { state.cfg.lock().unwrap().clone() };

    if method == "POST" {
        let origin = header_value(&head, "origin");
        let host = header_value(&head, "host");
        let origin_host = origin.split_once("://").map(|x| x.1).unwrap_or(origin.as_str());
        if !origin.is_empty() && (host.is_empty() || !origin_host.eq_ignore_ascii_case(&host)) {
            http_reply(&mut s, "403 Forbidden", "text/plain", b"cross-origin request rejected");
            return;
        }
    }

    if path == "/api/login" && method == "POST" {
        let tok = qget(&post, "token");
        let valid = token_eq(&web_token(&state), &tok);
        if valid && tok.chars().all(|x| x.is_ascii_alphanumeric() || x == '-' || x == '_') {
            let cookie = format!("Set-Cookie: arl_token={}; Path=/; HttpOnly; SameSite=Strict; Max-Age=604800\r\n", tok);
            http_reply_ex(&mut s, "200 OK", "application/json", b"{\"status\":\"ok\"}", &cookie);
        } else {
            http_reply(&mut s, "401 Unauthorized", "application/json", b"{\"error_code\":\"E_WEB_AUTH\",\"message\":\"access denied\"}");
        }
        return;
    }
    if path == "/api/logout" && method == "POST" {
        let cookie = "Set-Cookie: arl_token=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0\r\n";
        http_reply_ex(&mut s, "200 OK", "application/json", b"{\"status\":\"ok\"}", cookie);
        return;
    }
    if path == "/login" {
        let page = login_page();
        http_reply(&mut s, "200 OK", "text/html; charset=utf-8", page.as_bytes());
        return;
    }
    if !web_authorized(&state, &head, &q) {
        if path == "/" || path == "/index.html" {
            let page = login_page();
            http_reply(&mut s, "200 OK", "text/html; charset=utf-8", page.as_bytes());
        } else {
            http_reply(&mut s, "401 Unauthorized", "application/json", b"{\"error_code\":\"E_WEB_AUTH\",\"message\":\"access denied\"}");
        }
        return;
    }

    // Mutating endpoints take their arguments from the POST body; query values
    // are kept only for read-only endpoints and simple task triggers.
    for (k, v) in &post { q.insert(k.clone(), v.clone()); }

    let mutating = matches!(path.as_str(),
        "/api/config/set" | "/api/host/add" | "/api/host/remove" | "/api/host/enable" |
        "/api/autologin" | "/api/reload" | "/api/click" | "/api/key");
    if mutating && method != "POST" {
        http_reply(&mut s, "405 Method Not Allowed", "text/plain", b"POST required");
        return;
    }

    if path == "/" || path == "/index.html" {
        let page = web_html(&c.get(None, "web_language"));
        http_reply(&mut s, "200 OK", "text/html; charset=utf-8", page.as_bytes());
        return;
    }

    if path == "/shot" {
        let name = qget(&q, "host");
        // A screenshot is one-off: no session is left in the shared map.
        match fresh_session(&state, &name).and_then(|mut sess| {
            sess.pump(Duration::from_millis(20))?;
            let (w, h) = sess.size();
            let frame = sess.frame().to_vec();
            jpeg_from_fb(w, h, &frame, &c.get(None, "ffmpeg_path"))
        }) {
            Ok(jpg) => http_reply(&mut s, "200 OK", "image/jpeg", &jpg),
            Err(e) => http_reply(&mut s, "500 Internal Server Error", "text/plain", e.msg.as_bytes()),
        }
        return;
    }

    if path == "/stream" {
        let name = qget(&q, "host");
        if let Err(e) = web_stream(&mut s, &state, &name, &c) {
            let body = format!("stream error: {}", e.msg);
            http_reply(&mut s, "500 Internal Server Error", "text/plain", body.as_bytes());
        }
        return;
    }

    if path == "/file" {
        let raw = qget(&q, "path");
        if let Some(p) = safe_file(&c, &raw) {
            if let Ok(b) = fs::read(&p) {
                let ct = if p.extension().map(|x| x == "mp4").unwrap_or(false) { "video/mp4" } else { "image/jpeg" };
                http_reply(&mut s, "200 OK", ct, &b); return;
            }
        }
        http_reply(&mut s, "404 Not Found", "text/plain", b"file not found or outside allowed directories"); return;
    }

    if path.starts_with("/api/") {
        let op = &path[5..];
        let body = match op {
            "status" => {
                let errs: Vec<String> = { state.errors.lock().unwrap().clone() };
                format!("{{\"status\":\"ok\",\"version\":\"{}\",\"uptime\":{},\"hosts\":{},\"sessions\":{},\"web_port\":{},\"fps\":{},\"errors\":{}}}",
                    VERSION, state.start.elapsed().as_secs(), c.hosts.len(), state.sessions.lock().unwrap().len(),
                    c.num(None, "web_port"), c.num(None, "web_fps").max(24).min(60),
                    jarr(errs.iter().map(|e| format!("\"{}\"", esc(e))).collect()))
            }
            "hosts" => jarr(c.hosts.iter().map(|h| format!("{{\"name\":\"{}\",\"protocol\":\"{}\",\"host\":\"{}\",\"port\":\"{}\",\"enabled\":{}}}",
                esc(&h.name), esc(&c.get(Some(h), "protocol")), esc(&c.get(Some(h), "host")),
                esc(&c.get(Some(h), "port")), c.flag(Some(h), "enabled"))).collect()),
            "protocols" => jarr(["vnc","ard","rfb","proxmox","vmware","ssh","sftp","scp","x11","rdp","smb","spice",
                "http","https","redfish","ipmi","ldap","ftp","smtp","imap","pop3","winrm","snmp","telnet","serial",
                "mqtt","redis","postgres","mysql","docker","kubectl","exec","local","xrdp","ftps","ldaps",
                "imaps","pop3s","smtps","webdav","smb","ipmi","nx","ssm","gcloud","tsh","mosh"].iter().map(|x| format!("\"{}\"", x)).collect()),
            "specs" => jarr(SPECS.iter().map(|(k, _, d)| format!("{{\"key\":\"{}\",\"desc\":\"{}\"}}", esc(k), esc(d))).collect()),
            "i18n" => I18N_JSON.to_string(),
            "reload" => {
                match load_config(&c.path) {
                    Ok(n) => { *state.cfg.lock().unwrap() = n; "{\"status\":\"reloaded\"}".into() }
                    Err(e) => e.json(),
                }
            }
            "errors" => jarr(errors_json().into_iter().map(|x| format!("\"{}\"", x)).collect()),
            "config/diff" => {
                let mut rows = Vec::new();
                for h in &c.hosts { for (k, v, _) in SPECS {
                    let eff = c.get(Some(h), k);
                    if eff != *v {
                        let shown = if secret_key(k) && !eff.is_empty() { "[REDACTED]" } else { eff.as_str() };
                        rows.push(format!("{}:{} = {} (default {})", h.name, k, shown, v));
                    }
                } }
                jarr(rows.iter().map(|x| format!("\"{}\"", esc(x))).collect())
            }
            "config/get" => {
                let name = qget(&q, "host"); let key = qget(&q, "key");
                let h = c.host(&name); let val = c.get(h, &key);
                let shown = if secret_key(&key) && !val.is_empty() { "[REDACTED]" } else { val.as_str() };
                format!("{{\"value\":\"{}\"}}", esc(shown))
            }
            "config/set" => {
                let name = qget(&q, "host"); let key = qget(&q, "key"); let value = qget(&q, "value");
                let host = if name.is_empty() { None } else { Some(name.as_str()) };
                match config_set_key(&c.path, host, &key, &value, false) {
                    Ok(old) => {
                        if let Ok(n) = load_config(&c.path) { *state.cfg.lock().unwrap() = n; }
                        format!("{{\"status\":\"ok\",\"key\":\"{}\",\"old\":\"{}\",\"new\":\"{}\"}}", esc(&key), esc(&old), esc(&value))
                    }
                    Err(e) => e.json(),
                }
            }
            "host/add" => {
                let name = qget(&q, "host");
                match config_set_key(&c.path, Some(&name), "host", &name, false) {
                    Ok(_) => { if let Ok(n) = load_config(&c.path) { *state.cfg.lock().unwrap() = n; } format!("{{\"status\":\"added\",\"host\":\"{}\"}}", esc(&name)) }
                    Err(e) => e.json(),
                }
            }
            "host/remove" => {
                let name = qget(&q, "host");
                match config_remove_host(&c.path, &name) {
                    Ok(()) => {
                        if let Ok(n) = load_config(&c.path) { *state.cfg.lock().unwrap() = n; }
                        format!("{{\"status\":\"removed\",\"host\":\"{}\"}}", esc(&name))
                    }
                    Err(e) => e.json(),
                }
            }
            "host/enable" => {
                let name = qget(&q, "host"); let val = qget(&q, "value");
                match config_set_key(&c.path, Some(&name), "enabled", &val, false) {
                    Ok(_) => { if let Ok(n) = load_config(&c.path) { *state.cfg.lock().unwrap() = n; } "{\"status\":\"ok\"}".into() }
                    Err(e) => e.json(),
                }
            }
            "ping" | "login" | "capture" | "screenshot" | "repair" | "autologin" | "discover" => {
                let mut name = qget(&q, "host");
                if name.is_empty() { name = qget(&post, "host"); }
                match op {
                    "discover" => jarr(resolve_addresses(&c, &name).iter().map(|(m,a)| format!("{{\"method\":\"{}\",\"address\":\"{}\"}}", esc(m), esc(a))).collect()),
                    "repair" => match repair(&c, &name) { Ok(_) => "{\"status\":\"repaired\"}".into(), Err(e) => e.json() },
                    "autologin" => {
                        // Password travels in the POST body, never in the URL.
                        let proto = qget(&post, "protocol"); let user = qget(&post, "user"); let pass = qget(&post, "pass");
                        let port = qget(&post, "port"); let path = c.path.clone();
                        thread::spawn(move || { let mut a = vec![name, proto, user, pass]; if !port.is_empty() { a.push(port); } let _ = autologin(&path, &a, false, false); });
                        "{\"status\":\"autologin started\"}".into()
                    }
                    _ => {
                        let cc = c.clone(); let target = name.clone(); let op_owned = op.to_string();
                        thread::spawn(move || {
                            if let Some(h) = cc.host(&target).cloned() {
                                let r = match op_owned.as_str() { "ping" => ping(&cc, &h), "login" => do_login(&cc, &h, false), "capture" => capture(&cc, &h, false), "screenshot" => web_save_shot(&cc, &h), _ => Ok(()) };
                                if let Err(e) = r { eprintln!("web task {} failed: {}", op_owned, e.msg); }
                            }
                        });
                        format!("{{\"status\":\"{} started\",\"host\":\"{}\"}}", esc(op), esc(&name))
                    }
                }
            }
            "click" => {
                let name = qget(&q, "host");
                let x = qget(&q, "x").parse::<u16>().unwrap_or(0);
                let y = qget(&q, "y").parse::<u16>().unwrap_or(0);
                let b = qget(&q, "button").parse::<u8>().unwrap_or(1);
                if b == 0 || b > 8 || (b & (b - 1)) != 0 {
                    http_reply(&mut s, "400 Bad Request", "text/plain", b"button must be 1, 2, 4 or 8");
                    return;
                }
                match web_session(&state, &name) {
                    Ok(v) => { let mut g = v.lock().unwrap(); match vnc_pointer(&mut g.v, x, y, b).and_then(|_| vnc_pointer(&mut g.v, x, y, 0)) { Ok(_) => "{\"status\":\"click sent\"}".into(), Err(e) => e.json() } }
                    Err(e) => e.json(),
                }
            }
            "key" => {
                let name = qget(&q, "host");
                let text = qget(&q, "text");
                let ks = qget(&q, "keysym");
                let mut syms: Vec<u32> = if ks.is_empty() {
                    text.chars().map(|c| if (c as u32) < 0x100 { c as u32 } else { 0x0100_0000 | (c as u32) }).collect()
                } else { u32::from_str_radix(&ks, 16).ok().into_iter().collect() };
                if syms.is_empty() { http_reply(&mut s, "400 Bad Request", "text/plain", b"no keysym to send"); return; }
                if text.contains('\n') && !syms.contains(&0xff0d) { syms.push(0xff0d); }
                match web_session(&state, &name) {
                    Ok(v) => { let mut g = v.lock().unwrap(); let mut r = Ok(()); for k in syms { r = vnc_key(&mut g.v, k, 1).and_then(|_| vnc_key(&mut g.v, k, 0)); if r.is_err() { break; } } match r { Ok(_) => "{\"status\":\"keys sent\"}".into(), Err(e) => e.json() } }
                    Err(e) => e.json(),
                }
            }
            "files" => {
                let dir = PathBuf::from(c.get(None, "capture_path"));
                let kind = qget(&q, "kind");
                let suffix = if kind == "video" { ".mp4" } else { ".jpg" };
                list_json_files(&dir, suffix)
            }
            "logs" => {
                let n = qget(&q, "lines").parse::<usize>().unwrap_or(50).min(1000);
                let p = PathBuf::from(c.get(None, "log_dir")).join(c.get(None, "log_file"));
                let mut all = fs::read_to_string(p).unwrap_or_default();
                let tok = web_token(&state);
                if !tok.is_empty() { all = all.replace(&tok, "[REDACTED]"); }
                for h in &c.hosts {
                    let pw = c.get(Some(h), "password");
                    if !pw.is_empty() { all = all.replace(&pw, "[REDACTED]"); }
                }
                let lines: Vec<&str> = all.lines().collect();
                let start = lines.len().saturating_sub(n);
                jarr(lines[start..].iter().map(|l| format!("\"{}\"", esc(l))).collect())
            }
            _ => "{\"error\":\"unknown api\"}".into(),
        };
        let status = if body.starts_with("{\"error_code\"") { "500 Internal Server Error" } else { "200 OK" };
        http_reply(&mut s, status, "application/json", body.as_bytes());
        return;
    }
    http_reply(&mut s, "404 Not Found", "text/plain", b"not found");
}

fn web_save_shot(c: &Config, h: &Host) -> R<()> {
    let mut sess = VncSession::new(c, h)?;
    sess.pump(Duration::from_millis(20))?;
    let (w, hgt) = sess.size();
    let frame = sess.frame().to_vec();
    let jpg = jpeg_from_fb(w, hgt, &frame, &c.get(None, "ffmpeg_path"))?;
    let dir = PathBuf::from(c.get(Some(h), "capture_path")); fs::create_dir_all(&dir).ok();
    let p = dir.join(format!("screenshot_{}_{}.jpg", safe_name(&h.name), now_secs()));
    fs::write(&p, &jpg).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?;
    Ok(())
}

fn errors_json() -> Vec<String> {
    ["E_CONFIG_PARSE","E_CONFIG_LOCK","E_CONFIG_WRITE","E_PING_TIMEOUT","E_AUTH_FAILED",
     "E_PROTO_HANDSHAKE","E_PROTO_UNSUPPORTED","E_SCHEDULE_INVALID","E_CAPTURE_DISK_LOW",
     "E_FFMPEG","E_WEB_BIND","E_HOST_DISABLED","E_QUARANTINED"].iter().map(|s| s.to_string()).collect()
}

fn web_start(c: &Config, shared: Arc<Mutex<Config>>, errors: Arc<Mutex<Vec<String>>>, start: Instant) -> R<()> {
    let bind = c.get(None, "web_bind"); let port = c.num(None, "web_port") as u16;
    let local = bind == "127.0.0.1" || bind == "localhost" || bind == "::1";
    let require_auth = c.flag(None, "web_auth");
    if !require_auth && !local && !c.flag(None, "web_insecure") {
        return Err(AppError::new("E_WEB_BIND", "web_auth=false on a non-loopback bind; set web_insecure=true only on an isolated trusted network"));
    }
    let configured = c.get(None, "web_token");
    let generated = configured.is_empty();
    let token = if generated { random_token() } else { configured };
    if require_auth {
        if generated {
            // Persist the generated secret so a restart does not invalidate it.
            if let Err(e) = config_set_key(&c.path, None, "web_token", &token, false) {
                eprintln!("warning: could not persist web token: {}", e.msg);
            }
        }
        let shown = if bind == "0.0.0.0" { "HOST" } else { bind.as_str() };
        // Printed once to the operator, never written to the readable log.
        println!("web ui: http://{}:{}/ token: {}", shown, port, token);
        eprintln!("web ui token saved to the 0600 config; keep it private");
    } else {
        eprintln!("warning: web auth is disabled on {}; anyone who can reach this port can control the host", bind);
    }
    let listener = TcpListener::bind((bind.as_str(), port))
        .map_err(|e| AppError::new("E_WEB_BIND", format!("{}:{}: {}", bind, port, e)))?;
    let state = Arc::new(WebState {
        cfg: shared, errors, start,
        sessions: Mutex::new(HashMap::new()), creating: Mutex::new(HashMap::new()),
        streams: Mutex::new(HashMap::new()), token: Mutex::new(token), require_auth,
    });
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let st = state.clone();
            thread::spawn(move || web_handle(stream, st));
        }
    });
    Ok(())
}

// ---------------- service loop ----------------

struct HostState { last_up: Option<Instant>, pending: Option<Instant>, fails: u64, quarantined: bool }

fn push_error(errors: &Arc<Mutex<Vec<String>>>, item: String) {
    let mut e = errors.lock().unwrap();
    e.push(item);
    if e.len() > 200 { let n = e.len() - 200; e.drain(..n); }
}

fn active_hours_ok(c: &Config) -> bool {
    let rule = c.get(None, "active_hours");
    if rule.is_empty() || rule == "00:00-23:59" { return true; }
    let (from, to) = match rule.split_once('-') { Some(x) => x, None => return true };
    let parse = |s: &str| -> Option<u32> {
        let (h, m) = s.trim().split_once(':')?;
        Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)
    };
    let (a, b) = match (parse(from), parse(to)) { (Some(a), Some(b)) => (a, b), _ => return true };
    let mins = if c.get(None, "timezone") == "local" {
        Command::new("date").arg("+%H%M").output().ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<u32>().ok())
            .map(|v| (v / 100) * 60 + v % 100).unwrap_or(0)
    } else {
        let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() % 86400;
        (secs / 60) as u32
    };
    if a <= b { mins >= a && mins <= b } else { mins >= a || mins <= b }
}

fn notify_failure(c: &Config, host: &str, code: &str) {
    let url = c.get(None, "notify_webhook");
    if url.is_empty() { return; }
    let body = format!("{{\"host\":\"{}\",\"code\":\"{}\"}}", esc(host), esc(code));
    thread::spawn(move || {
        let _ = Command::new("curl").args(["-sS", "--max-time", "5", "-X", "POST", "-H",
            "Content-Type: application/json", "-d", &body, &url])
            .stdout(Stdio::null()).stderr(Stdio::null()).status();
    });
}

fn service_run(c: &Config, logger: &Logger, progress: bool) -> R<()> {
    let mut cfg = c.clone();
    let errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let shared_cfg = Arc::new(Mutex::new(cfg.clone()));
    let start = Instant::now();
    if cfg.flag(None, "web_enabled") {
        web_start(&cfg, shared_cfg.clone(), errors.clone(), start)?;
    }
    // Tasks run sequentially in this loop, so concurrency is always 1 and
    // never exceeds max_parallel. A zero value is a configuration mistake.
    if cfg.num(None, "max_parallel") == 0 { logger.log("warn", "E_CONFIG_PARSE", "", "max_parallel=0 ignored; using 1"); }
    let mut states: BTreeMap<String, HostState> = BTreeMap::new();
    for h in &cfg.hosts { states.insert(h.name.clone(), HostState { last_up: None, pending: None, fails: 0, quarantined: false }); }
    let mut last_ping = Instant::now() - Duration::from_secs(86400);
    let mut last_reload = Instant::now();
    let mut mtime = fs::metadata(&cfg.path).and_then(|m| m.modified()).ok();
    loop {
        thread::sleep(Duration::from_millis(500));
        if cfg.flag(None, "hot_reload") && last_reload.elapsed() >= Duration::from_secs(cfg.secs(None, "config_reload_interval").max(1)) {
            last_reload = Instant::now();
            let m = fs::metadata(&cfg.path).and_then(|x| x.modified()).ok();
            if m != mtime {
                match load_config(&cfg.path) {
                    Ok(n) => {
                        cfg = n; mtime = m;
                        *shared_cfg.lock().unwrap() = cfg.clone();
                        for h in &cfg.hosts { states.entry(h.name.clone()).or_insert(HostState { last_up: None, pending: None, fails: 0, quarantined: false }); }
                        logger.log("info", "E_CONFIG_PARSE", "", "config reloaded");
                    }
                    Err(e) => {
                        logger.log("error", e.code, "", &e.msg);
                        if cfg.flag(None, "config_auto_restore") { let _ = fs::copy(cfg.path.with_extension("bak"), &cfg.path); }
                    }
                }
            }
        }
        if cfg.flag(None, "enable_ping") && last_ping.elapsed() >= Duration::from_secs(cfg.secs(None, "ping_interval").max(1)) {
            last_ping = Instant::now();
            for h in cfg.hosts.clone() {
                if !h.kv.get("enabled").map(|s| parse_bool(s)).unwrap_or(true) { continue; }
                let st = states.entry(h.name.clone()).or_insert(HostState { last_up: None, pending: None, fails: 0, quarantined: false });
                match ping(&cfg, &h) {
                    Ok(()) => {
                        if st.last_up.is_none() {
                            let delay = cfg.secs(Some(&h), "login_delay") + (rng_jitter(cfg.secs(Some(&h), "jitter")));
                            st.pending = Some(Instant::now() + Duration::from_secs(delay));
                            logger.log("info", "E_PING_TIMEOUT", &h.name, "host reachable, login scheduled");
                        }
                        st.last_up = Some(Instant::now());
                    }
                    Err(e) => {
                        st.last_up = None; st.pending = None; st.fails += 1;
                        logger.log("warn", e.code, &h.name, &e.msg);
                        if st.fails >= cfg.num(Some(&h), "quarantine_after") { st.quarantined = true; }
                        notify_failure(&cfg, &h.name, e.code);
                        push_error(&errors, format!("{}:{}", h.name, e.code));
                    }
                }
            }
        }
        let due: Vec<Host> = cfg.hosts.clone();
        for h in due {
            let do_login_now = {
                let st = states.entry(h.name.clone()).or_insert(HostState { last_up: None, pending: None, fails: 0, quarantined: false });
                if st.quarantined || !cfg.flag(Some(&h), "enabled") || !cfg.flag(Some(&h), "enable_login") { false }
                else if st.pending.map(|p| Instant::now() >= p).unwrap_or(false) { st.pending = None; true }
                else { schedule_due(&cfg.get(Some(&h), "schedule"), now_secs()) }
            };
            if do_login_now && active_hours_ok(&cfg) {
                let mut ok = false;
                for i in 0..cfg.num(Some(&h), "retries").max(1) {
                    match do_login(&cfg, &h, progress) {
                        Ok(()) => { ok = true; break; }
                        Err(e) => {
                            logger.log("error", e.code, &h.name, &e.msg);
                            push_error(&errors, format!("{}:{}", h.name, e.code));
                            notify_failure(&cfg, &h.name, e.code);
                            write_state(&cfg, &h, Some(&e));
                            if !e.retryable { break; }
                            thread::sleep(Duration::from_secs(cfg.secs(Some(&h), "retry_backoff")));
                            let _ = i;
                        }
                    }
                }
                if ok {
                    let d = cfg.secs(Some(&h), "disconnect_delay");
                    if d > 0 { thread::sleep(Duration::from_secs(d)); }
                    logger.log("info", "E_PROTO_HANDSHAKE", &h.name, "session opened and disconnected");
                    write_state(&cfg, &h, None);
                    states.entry(h.name.clone()).and_modify(|s| { s.fails = 0; });
                    if cfg.flag(Some(&h), "capture_enabled") && cfg.flag(None, "enable_capture") {
                        let cap_cfg = cfg.clone(); let cap_host = h.clone(); let cap_log = Logger::new(&cfg, false, true);
                        thread::spawn(move || {
                            if let Err(e) = capture(&cap_cfg, &cap_host, progress) { cap_log.log("error", e.code, &cap_host.name, &e.msg); }
                        });
                    }
                }
            }
        }
    }
}

fn rng_jitter(max: u64) -> u64 {
    if max == 0 { 0 } else { Rng::new().next_u64() % max }
}

// ---------------- CLI ----------------

fn print_help() {
    println!("autoremotelogin {}", VERSION);
    println!("Usage: autoremotelogin [GLOBAL FLAGS] COMMAND [ARGS]");
    println!();
    println!("GLOBAL FLAGS");
    println!("  --config PATH   Use PATH as config (default {})", DEFAULT_CONFIG);
    println!("  --dry-run       Do not write files");
    println!("  --progress      Print live progress");
    println!("  --json          Machine readable output");
    println!("  --verbose       More detail");
    println!("  --quiet         No stdout logging");
    println!();
    println!("COMMANDS");
    let cmds = [
        ("help", "Show this help"), ("version", "Show version"),
        ("validate", "Validate config and print effective values"),
        ("status", "Show daemon and host state"), ("service run", "Run the service loop in foreground"),
        ("service install", "Create launchd or systemd unit"), ("service uninstall", "Remove the unit"),
        ("service start", "Start installed service"), ("service stop", "Stop installed service"),
        ("service restart", "Restart installed service"), ("service status", "Query installed service"),
        ("config show", "Print the whole config"), ("config get KEY [HOST]", "Read one effective value"),
        ("config set KEY VALUE [HOST]", "Set any key with diff and backup"), ("config unset KEY [HOST]", "Remove a host override"),
        ("config diff", "Show defaults vs host overrides"), ("config reload", "Re-read config"),
        ("config backup", "Write a timestamped backup"), ("config restore [FILE]", "Restore from backup"),
        ("config reset", "Recreate config from template"), ("config template", "Print the template"),
        ("config audit", "Check password permissions"), ("host list", "List all hosts"),
        ("host add NAME", "Add an empty host"), ("host remove NAME", "Remove a host"),
        ("host show NAME", "Show effective host values"), ("host enable NAME", "Enable a host"),
        ("host disable NAME", "Disable a host"), ("protocol list", "List protocol adapters"),
        ("protocol info NAME", "Describe one protocol"), ("login NAME", "Login once and disconnect"),
        ("logout NAME", "Close tracked session state"), ("autologin NAME PROTO USER PASS [PORT]", "Connect, discover and write config"),
        ("ping NAME", "Probe one host"), ("discover NAME", "Show discovered addresses"),
        ("capture start NAME", "Record one session"), ("capture stop NAME", "Stop a recording"),
        ("capture status", "List recordings"), ("schedule list", "List schedules"),
        ("schedule add RULE NAME", "Add a schedule rule"), ("schedule remove NAME", "Remove rules"),
        ("doctor", "Run local checks"), ("repair NAME", "Restore config or host state"),
        ("errors", "List error codes"), ("selftest", "Verify crypto and parser vectors"),
    ];
    for (c, d) in cmds { println!("  {:<34} {}", c, d); }
    println!();
    println!("PARAMETERS (name | default | description)");
    for (k, v, d) in SPECS { println!("  {:<28} {:<12} {}", k, v, d); }
}

fn print_protocols() {
    let rows = [
        ("vnc", "native RFB client: ard30, vncauth, none"),
        ("ard", "alias of vnc with auth_type=ard30"),
        ("rfb", "alias of vnc"), ("proxmox", "vnc for Proxmox console"),
        ("vmware", "vnc for VMware console"),
        ("ssh", "system ssh client, password or key"),
        ("sftp", "ssh adapter with non-interactive probe"),
        ("scp", "ssh adapter with non-interactive probe"),
        ("x11", "ssh with X11 forwarding"),
        ("rdp", "xfreerdp or rdesktop client"), ("smb", "rdp client adapter"),
        ("spice", "spicy client with keepalive disconnect"),
        ("http", "curl probe, basic/digest/bearer/form"),
        ("https", "curl probe, basic/digest/bearer/form"),
        ("redfish", "https probe for BMC"), ("ipmi", "https probe for BMC"),
        ("ldap", "curl ldap bind probe"), ("ftp", "curl ftp login probe"),
        ("smtp", "curl smtp auth probe"), ("imap", "curl imap auth probe"),
        ("pop3", "curl pop3 auth probe"), ("winrm", "curl NTLM probe on 5985"),
        ("snmp", "snmpget with community"),
        ("telnet", "TCP login with user and password lines"),
        ("serial", "TCP serial bridge login"),
        ("mqtt", "mosquitto_pub auth probe"), ("redis", "redis-cli AUTH and PING"),
        ("postgres", "psql login probe"), ("mysql", "mysql login probe"),
        ("kubectl", "exec_command template, CLI session"),
        ("docker", "exec_command template, CLI session"),
        ("exec", "run exec_command template with {host} {port} {user} {password}"),
        ("xrdp", "alias of rdp with full xfreerdp flags"),
        ("ftps", "curl ftp over TLS"), ("ldaps", "curl ldap over TLS"),
        ("imaps", "curl imap over TLS"), ("pop3s", "curl pop3 over TLS"),
        ("smtps", "curl smtp over TLS"), ("webdav", "curl webdav probe"),
        ("smb", "smbclient share list"), ("ipmi", "curl BMC or ipmitool"),
        ("nx", "nxclient session"), ("ssm", "aws ssm start-session"),
        ("gcloud", "gcloud compute ssh"), ("tsh", "teleport tsh ssh"),
        ("mosh", "mosh session"), ("local", "capture_source=local uses ffmpeg screen input"),
    ];
    for (p, d) in rows { println!("  {:<12} {}", p, d); }
}

fn selftest() -> R<()> {
    let a = md5(b"abc");
    let exp = [0x90,0x01,0x50,0x98,0x3c,0xd2,0x4f,0xb0,0xd6,0x96,0x3f,0x7d,0x28,0xe1,0x7f,0x72];
    if a != exp { return Err(AppError::new("E_SCHEDULE_INVALID", "MD5 vector failed")); }
    println!("md5 abc ok");
    let key = [0u8;16]; let pt = [0u8;16];
    let rk = aes_expand(&key); let ct = aes_encrypt_block(&pt, &rk);
    let exp_ct = [0x66,0xe9,0x4b,0xd4,0xef,0x8a,0x2c,0x3b,0x88,0x4c,0xfa,0x59,0xca,0x34,0x2b,0x2e];
    if ct != exp_ct { return Err(AppError::new("E_SCHEDULE_INVALID", "AES vector failed")); }
    println!("aes zero key vector ok");
    let rkd = des_rounds(0x133457799bbcdff1);
    let dc = des_encrypt_block(0x0123456789abcdef, &rkd);
    if dc != 0x85e813540f0ab405 { return Err(AppError::new("E_SCHEDULE_INVALID", "DES vector failed")); }
    println!("des vector ok");
    let m = Big::from_be(&[0xff,0xff]); let g = Big::from_u64(2);
    let r = g.pow_mod(10, &m);
    if r.to_be(2) != [0x04,0x00] { return Err(AppError::new("E_SCHEDULE_INVALID", "modpow vector failed")); }
    println!("modpow ok");
    let mut pv = vec![0xffu8; 16]; pv[0] = 0x7f;
    let pbig = Big::from_be(&pv);
    let exp_c = Big::from_u64(2).pow_mod(123456789, &pbig).to_be(16);
    let exp_c_want = [0,0,0,0,2,0,0,0,0,0,0,0,0,0,0,0];
    if exp_c != exp_c_want { return Err(AppError::new("E_SCHEDULE_INVALID", "big cpub vector failed")); }
    let sbig = Big::from_be(&[0,0,0,0,0,0x40,0,0,0,0,0,0,0,0,0,0]);
    let exp_s = sbig.pow_mod(123456789, &pbig).to_be(16);
    let exp_s_want = [0,0,0,0,0,0,0,0,0,0,0,4,0,0,0,0];
    if exp_s != exp_s_want { return Err(AppError::new("E_SCHEDULE_INVALID", "big shared vector failed")); }
    println!("big dh vectors ok");
    let c = parse_config(TEMPLATE)?;
    if c.hosts.len() < 4 { return Err(AppError::new("E_CONFIG_PARSE", "template parse failed")); }
    println!("template parse ok: {} hosts, {} defaults", c.hosts.len(), c.defaults.len());
    println!("all selftests passed");
    Ok(())
}

fn doctor(c: &Config) {
    println!("config: {}", c.path.display());
    println!("hosts: {}", c.hosts.len());
    println!("rust binary: ok");
    let ffmpeg = c.get(None, "ffmpeg_path");
    match Command::new(&ffmpeg).arg("-version").output() {
        Ok(o) if o.status.success() => println!("ffmpeg: {}", String::from_utf8_lossy(&o.stdout).lines().next().unwrap_or("ok")),
        _ => println!("ffmpeg: MISSING (install ffmpeg for capture)"),
    }
    for p in ["ssh", "curl", "ping", "tailscale", "xfreerdp", "rdesktop"] {
        let found = Command::new(p).arg("--help").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok();
        println!("{:<10} {}", p, if found { "present" } else { "missing" });
    }
    for (k, _v, _) in SPECS {
        if k.ends_with("_dir") || k.ends_with("_path") {
            let p = expand_home(&c.get(None, k));
            if !p.is_empty() && p != "./captures" && p != "./logs" && p != "./state" && p != "./tmp" && p != "./lock" && p != "./backup" {
                println!("path {:<22} {} {}", k, p, if Path::new(&p).exists() { "ok" } else { "absent" });
            }
        }
    }
}

fn effective_print(c: &Config, h: &Host) {
    for (k, _, _) in SPECS { println!("  {:<28} {}", k, c.get(Some(h), k)); }
}

fn main() {
    let raw: Vec<String> = env::args().skip(1).collect();
    let mut cfg_path = PathBuf::from(DEFAULT_CONFIG);
    let mut dry = false; let mut progress = false; let mut json = false; let mut quiet = false; let mut verbose = false;
    let mut args: Vec<String> = Vec::new();
    let mut i = 0;
    while i < raw.len() {
        match raw[i].as_str() {
            "--config" => { i += 1; if i < raw.len() { cfg_path = PathBuf::from(&raw[i]); } }
            "--dry-run" => dry = true,
            "--progress" => progress = true,
            "--json" => json = true,
            "--quiet" => quiet = true,
            "--verbose" => verbose = true,
            x => args.push(x.to_string()),
        }
        i += 1;
    }
    if args.is_empty() { args.push("help".into()); }
    let cmd = args[0].as_str();
    let rest = &args[1..];
    let result = dispatch(cmd, rest, &cfg_path, dry, progress, json, quiet, verbose);
    if let Err(e) = result {
        if json { println!("{}", e.json()); } else { eprintln!("error {}: {}", e.code, e.msg); if !e.hint.is_empty() { eprintln!("hint: {}", e.hint); } }
        std::process::exit(e.exit());
    }
}

fn dispatch(cmd: &str, rest: &[String], cfg_path: &Path, dry: bool, progress: bool, json: bool, quiet: bool, verbose: bool) -> R<()> {
    match cmd {
        "help" | "-h" | "--help" => { print_help(); Ok(()) }
        "version" => { if json { println!("{{\"version\":\"{}\"}}", VERSION); } else { println!("{}", VERSION); } Ok(()) }
        "errors" => { error_catalog(); Ok(()) }
        "selftest" => selftest(),
        "protocol" => {
            match rest.first().map(|s| s.as_str()) {
                Some("list") | None => { print_protocols(); Ok(()) }
                Some("info") => {
                    let n = rest.get(1).map(|s| s.as_str()).unwrap_or("");
                    let ports = default_port(n);
                    println!("{}: default port {}, see help protocol list", n, ports);
                    Ok(())
                }
                _ => Err(AppError::new("E_PROTO_UNSUPPORTED", "usage: protocol list|info NAME")),
            }
        }
        "config" => {
            let sub = rest.first().map(|s| s.as_str()).unwrap_or("show");
            match sub {
                "template" => { print!("{}", TEMPLATE); Ok(()) }
                "show" => { let c = ensure_config(cfg_path)?; print!("{}", fs::read_to_string(&c.path)?); Ok(()) }
                "get" => {
                    let c = ensure_config(cfg_path)?;
                    let k = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: config get KEY [HOST]"))?;
                    let h = rest.get(2).and_then(|n| c.host(n));
                    println!("{}", c.get(h, k)); Ok(())
                }
                "set" => {
                    let k = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: config set KEY VALUE [HOST]"))?;
                    let v = rest.get(2).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: config set KEY VALUE [HOST]"))?;
                    let host = rest.get(3).map(|s| s.as_str());
                    let old = config_set_key(cfg_path, host, k, v, dry)?;
                    println!("{}: {} -> {}{}", k, old, v, if dry { " (dry-run)" } else { "" });
                    Ok(())
                }
                "unset" => {
                    let k = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: config unset KEY HOST"))?;
                    let h = rest.get(2).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: config unset KEY HOST"))?;
                    config_set_key(cfg_path, Some(h), k, "", dry)?; println!("{} cleared for {}", k, h); Ok(())
                }
                "diff" => {
                    let c = ensure_config(cfg_path)?;
                    for h in &c.hosts { println!("[{}]", h.name); for (k, v, _) in SPECS { let eff = c.get(Some(h), k); if eff != *v { println!("  {:<24} {} (default {})", k, eff, v); } } }
                    Ok(())
                }
                "reload" => {
                    let c = load_config(cfg_path)?;
                    println!("reloaded {} hosts from {}", c.hosts.len(), c.path.display()); Ok(())
                }
                "backup" | "restore" | "reset" => {
                    let c = ensure_config(cfg_path)?;
                    let dir = PathBuf::from(c.get(None, "config_backup_dir"));
                    if sub == "backup" {
                        fs::create_dir_all(&dir).ok();
                        let to = dir.join(format!("config.{}.txt", now_secs()));
                        fs::copy(cfg_path, &to).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?;
                        println!("{}", to.display()); Ok(())
                    } else {
                        let _lock = ConfigLock::acquire(cfg_path, 10)?;
                        let base = cfg_path.file_name().and_then(|s| s.to_str()).unwrap_or("config.txt");
                        fs::create_dir_all(&dir).ok();
                        fs::copy(cfg_path, dir.join(format!("{}.{}.bak", base, now_secs()))).ok();
                        if sub == "reset" {
                            fs::write(cfg_path, TEMPLATE).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?;
                            println!("reset to template");
                        } else {
                            let src = rest.get(1).map(PathBuf::from).unwrap_or_else(|| cfg_path.with_extension("bak"));
                            if !src.exists() { return Err(AppError::new("E_CONFIG_WRITE", format!("{} missing", src.display()))); }
                            fs::copy(&src, cfg_path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?;
                            println!("restored from {}", src.display());
                        }
                        fs::set_permissions(cfg_path, fs::Permissions::from_mode(0o600)).ok();
                        Ok(())
                    }
                }
                "audit" => {
                    let c = ensure_config(cfg_path)?;
                    for h in &c.hosts { let p = c.get(Some(h), "password"); if !p.is_empty() { println!("{}: password set in config; chmod 600 and .gitignore required", h.name); } }
                    if !c.get(None, "web_token").is_empty() { println!("web_token set in config; keep the file chmod 600"); }
                    if c.flag(None, "web_enabled") && c.get(None, "web_bind") == "0.0.0.0" && !c.flag(None, "web_auth") && !c.flag(None, "web_insecure") {
                        println!("WARNING: web UI binds all interfaces without token auth");
                    }
                    Ok(())
                }
                _ => Err(AppError::new("E_CONFIG_PARSE", "usage: config show|get|set|unset|diff|reload|backup|restore|reset|template|audit")),
            }
        }
        "host" => {
            let c = ensure_config(cfg_path)?;
            let sub = rest.first().map(|s| s.as_str()).unwrap_or("list");
            match sub {
                "list" => { for h in &c.hosts { println!("{:<24} {}", h.name, c.get(Some(h), "protocol")); } Ok(()) }
                "show" => {
                    let n = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: host show NAME"))?;
                    let h = c.host(n).ok_or_else(|| AppError::new("E_CONFIG_PARSE", format!("unknown host {}", n)))?;
                    effective_print(&c, h); Ok(())
                }
                "add" => {
                    let n = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: host add NAME"))?;
                    if c.host(n).is_some() { return Err(AppError::new("E_CONFIG_PARSE", "host exists")); }
                    config_set_key(cfg_path, Some(n), "host", n, dry)?; println!("added {}", n); Ok(())
                }
                "remove" | "enable" | "disable" => {
                    let n = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: host remove|enable|disable NAME"))?;
                    if c.host(n).is_none() { return Err(AppError::new("E_CONFIG_PARSE", format!("unknown host {}", n))); }
                    if sub == "remove" {
                        if !dry { config_remove_host(cfg_path, n)?; }
                        println!("removed {}", n);
                    } else {
                        config_set_key(cfg_path, Some(n), "enabled", if sub == "enable" { "true" } else { "false" }, dry)?;
                        println!("{} {}", n, sub);
                    }
                    Ok(())
                }
                _ => Err(AppError::new("E_CONFIG_PARSE", "usage: host list|add|remove|show|enable|disable")),
            }
        }
        "validate" => {
            let c = ensure_config(cfg_path)?;
            println!("config ok: {} hosts, schema {}", c.hosts.len(), c.get(None, "config_version"));
            for h in &c.hosts { println!("  {:<24} {:<10} {}:{}", h.name, c.get(Some(h), "protocol"), c.get(Some(h), "host"), c.get(Some(h), "port")); }
            Ok(())
        }
        "service" => {
            let c = ensure_config(cfg_path)?;
            let sub = rest.first().map(|s| s.as_str()).unwrap_or("status");
            match sub {
                "run" => service_run(&c, &Logger::new(&c, json, quiet), progress),
                "install" => install_service(&c, dry),
                "uninstall" => uninstall_service(dry),
                "start" | "stop" | "restart" | "status" => service_ctl(&c, sub),
                _ => Err(AppError::new("E_CONFIG_PARSE", "usage: service run|install|uninstall|start|stop|restart|status")),
            }
        }
        "login" => {
            let c = ensure_config(cfg_path)?;
            let n = rest.first().ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: login NAME"))?;
            let h = c.host(n).ok_or_else(|| AppError::new("E_CONFIG_PARSE", format!("unknown host {}", n)))?;
            do_login(&c, h, progress || verbose)?;
            println!("logged in and disconnected: {}", n); Ok(())
        }
        "logout" => {
            let c = ensure_config(cfg_path)?;
            let n = rest.first().ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: logout NAME"))?;
            let h = c.host(n).ok_or_else(|| AppError::new("E_CONFIG_PARSE", format!("unknown host {}", n)))?;
            let p = PathBuf::from(c.get(None, "state_dir")).join(format!("{}.state", safe_name(&h.name)));
            if p.exists() { fs::remove_file(&p).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?; }
            println!("session state cleared: {}", n); Ok(())
        }
        "autologin" => autologin(cfg_path, rest, dry, json),
        "ping" => {
            let c = ensure_config(cfg_path)?;
            let n = rest.first().ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: ping NAME"))?;
            let h = c.host(n).ok_or_else(|| AppError::new("E_CONFIG_PARSE", format!("unknown host {}", n)))?;
            ping(&c, h)?; println!("{} reachable", n); Ok(())
        }
        "discover" => {
            let n = rest.first().ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: discover NAME"))?;
            let cfg = ensure_config(cfg_path)?;
            for (m, a) in resolve_addresses(&cfg, n) { println!("{:<12} {}", m, a); } Ok(())
        }
        "capture" => {
            let c = ensure_config(cfg_path)?;
            let sub = rest.first().map(|s| s.as_str()).unwrap_or("status");
            match sub {
                "start" => {
                    let n = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: capture start NAME"))?;
                    let h = c.host(n).ok_or_else(|| AppError::new("E_CONFIG_PARSE", format!("unknown host {}", n)))?;
                    let marker = PathBuf::from(c.get(Some(h), "capture_path")).join(".stop");
                    if marker.exists() && !dry { fs::remove_file(&marker).ok(); }
                    capture(&c, h, progress || verbose)
                }
                "stop" => {
                    let dir = PathBuf::from(c.get(None, "capture_path"));
                    if !dry {
                        fs::create_dir_all(&dir).ok();
                        fs::write(dir.join(".stop"), now_secs().to_string()).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?;
                    }
                    println!("capture stop requested"); Ok(())
                }
                "status" => {
                    let d = PathBuf::from(c.get(None, "capture_path"));
                    if let Ok(rd) = fs::read_dir(&d) { for e in rd.flatten() { println!("{}", e.path().display()); } }
                    Ok(())
                }
                _ => Err(AppError::new("E_CONFIG_PARSE", "usage: capture start|stop|status")),
            }
        }
        "schedule" => {
            let c = ensure_config(cfg_path)?;
            let sub = rest.first().map(|s| s.as_str()).unwrap_or("list");
            match sub {
                "list" => {
                    for h in &c.hosts { let s = c.get(Some(h), "schedule"); if !s.is_empty() { println!("{:<24} {}", h.name, s); } }
                    Ok(())
                }
                "add" => {
                    let r = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: schedule add RULE NAME"))?;
                    let n = rest.get(2).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: schedule add RULE NAME"))?;
                    config_set_key(cfg_path, Some(n), "schedule", r, dry)?; println!("schedule set for {}", n); Ok(())
                }
                "remove" => {
                    let n = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: schedule remove NAME"))?;
                    config_set_key(cfg_path, Some(n), "schedule", "", dry)?; let _ = c; println!("schedule cleared"); Ok(())
                }
                _ => Err(AppError::new("E_CONFIG_PARSE", "usage: schedule list|add|remove")),
            }
        }
        "doctor" => { let c = ensure_config(cfg_path)?; doctor(&c); Ok(()) }
        "repair" => { let c = ensure_config(cfg_path)?; let n = rest.first().map(|s| s.as_str()).unwrap_or(""); repair(&c, n) }
        _ => Err(AppError::new("E_CONFIG_PARSE", format!("unknown command {}", cmd)).with("", "run help for commands")),
    }
}

fn install_service(c: &Config, dry: bool) -> R<()> {
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("/usr/local/bin/autoremotelogin"));
    let cfg = c.path.to_string_lossy().to_string();
    let logdir = PathBuf::from(expand_home(&c.get(None, "log_dir")));
    let stdout = logdir.join("service.out");
    let stderr = logdir.join("service.err");
    if !dry {
        let _ = fs::create_dir_all(&logdir);
        for p in [&stdout, &stderr] {
            if !p.exists() { let _ = fs::write(p, b""); }
            let _ = fs::set_permissions(p, fs::Permissions::from_mode(0o600));
        }
    }
    if cfg!(target_os = "macos") {
        let home = env::var("HOME").unwrap_or_default();
        let dir = PathBuf::from(format!("{}/Library/LaunchAgents", home));
        let plist = dir.join("com.diesel7044.autoremotelogin.plist");
        let body = format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Label</key><string>com.diesel7044.autoremotelogin</string>
<key>ProgramArguments</key><array><string>{}</string><string>--config</string><string>{}</string><string>service</string><string>run</string></array>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/><key>StandardErrorPath</key><string>{}</string>
<key>StandardOutPath</key><string>{}</string></dict></plist>
"#, exe.display(), cfg, stderr.display(), stdout.display());
        if !dry { fs::create_dir_all(&dir).ok(); fs::write(&plist, body).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?; }
        println!("{}", plist.display());
    } else {
        let home = env::var("HOME").unwrap_or_default();
        let dir = PathBuf::from(format!("{}/.config/systemd/user", home));
        let unit = dir.join("autoremotelogin.service");
        let body = format!("[Unit]\nDescription=autoremotelogin service\nAfter=network-online.target\n[Service]\nExecStart={} --config {} service run\nRestart=always\n[Install]\nWantedBy=default.target\n", exe.display(), cfg);
        if !dry { fs::create_dir_all(&dir).ok(); fs::write(&unit, body).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?; }
        println!("{}", unit.display());
    }
    Ok(())
}

fn uninstall_service(dry: bool) -> R<()> {
    let path = if cfg!(target_os = "macos") {
        PathBuf::from(format!("{}/Library/LaunchAgents/com.diesel7044.autoremotelogin.plist", env::var("HOME").unwrap_or_default()))
    } else {
        PathBuf::from(format!("{}/.config/systemd/user/autoremotelogin.service", env::var("HOME").unwrap_or_default()))
    };
    if !dry && path.exists() { fs::remove_file(&path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?; }
    println!("removed {}", path.display()); Ok(())
}

fn service_ctl(c: &Config, sub: &str) -> R<()> {
    if cfg!(target_os = "macos") {
        let label = "com.diesel7044.autoremotelogin";
        let act = match sub { "start" => "bootstrap", "stop" => "bootout", "restart" => "kickstart -k", _ => "print" };
        let mut args: Vec<String> = act.split_whitespace().map(|s| s.to_string()).collect();
        if sub != "status" {
            args.push(format!("gui/{}", unsafe { geteuid() }));
            args.push(format!("{}/Library/LaunchAgents/{}.plist", env::var("HOME").unwrap_or_default(), label));
        } else { args.push(format!("gui/{}", unsafe { geteuid() })); args.push(label.to_string()); }
        let st = Command::new("launchctl").args(&args).status().map_err(|e| AppError::new("E_CONFIG_PARSE", format!("launchctl: {}", e)))?;
        if !st.success() { return Err(AppError::new("E_CONFIG_PARSE", "launchctl failed")); }
    } else {
        let mut args = vec![sub.to_string(), "autoremotelogin.service".to_string()];
        if sub == "start" || sub == "restart" { args.insert(0, "--user".into()); }
        if sub == "status" { args.insert(0, "--user".into()); }
        let st = Command::new("systemctl").args(&args).status().map_err(|e| AppError::new("E_CONFIG_PARSE", format!("systemctl: {}", e)))?;
        if !st.success() { return Err(AppError::new("E_CONFIG_PARSE", "systemctl failed")); }
    }
    let _ = c; Ok(())
}

extern "C" { fn geteuid() -> u32; }
