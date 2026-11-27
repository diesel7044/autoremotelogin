// autoremotelogin - config driven remote session opener and optional recorder.
// Single file, Rust standard library only. ASCII source.
// Build: rustc --edition 2021 -O autoremotelogin.rs -o autoremotelogin

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const VERSION: &str = "1.0.0";
const DEFAULT_CONFIG: &str = "autoremotelogin.conf.txt";

// name, default, description
const SPECS: &[(&str, &str, &str)] = &[
    ("config_version", "1", "Configuration schema version"),
    ("enabled", "true", "Enable this host or global feature"),
    ("protocol", "vnc", "vnc, ssh, rdp, http, https, telnet, exec, or alias"),
    ("auth_type", "ard30", "ard30, none, pubkey, password, bearer, or exec"),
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
    ("web_enabled", "false", "Start JSON status listener"),
    ("web_bind", "127.0.0.1", "Status listener bind address"),
    ("web_port", "8080", "Status listener port"),
    ("capture_enabled", "false", "Enable screen recording"),
    ("capture_path", "./captures", "Video and screenshot directory"),
    ("ffmpeg_path", "ffmpeg", "ffmpeg executable"),
    ("capture_hwaccel", "auto", "auto, videotoolbox, vaapi, nvenc, qsv, none"),
    ("capture_fps", "15", "Recording frame rate"),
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
    ("exec_command", "", "Command template for protocol exec"),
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
web_enabled           = false
web_bind              = 127.0.0.1
web_port              = 8080
capture_enabled       = false
capture_path          = ./captures
ffmpeg_path           = ffmpeg
capture_hwaccel       = auto
capture_fps           = 15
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

// ---------------- random ----------------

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
    }
    load_config(path)
}

struct ConfigLock { path: PathBuf }
impl ConfigLock {
    fn acquire(path: &Path, seconds: u64) -> R<ConfigLock> {
        let lock = path.with_extension("lock");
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

fn config_set_key(path: &Path, host_name: Option<&str>, key: &str, value: &str, dry: bool) -> R<String> {
    let lock = ConfigLock::acquire(path, 10)?;
    let _ = &lock;
    let text = fs::read_to_string(path).unwrap_or_default();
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
    let begin = match start { Some(x) => x, None => {
        lines.push(String::new()); lines.push(format!("[{}]", want));
        lines.len() - 1
    } };
    let mut old = String::new();
    let mut found = false;
    for i in begin..end {
        let t = lines[i].trim();
        if t.starts_with('[') && t.ends_with(']') { break; }
        if let Some((k, _)) = t.split_once('=') {
            if k.trim() == key {
                old = lines[i].split_once('=').unwrap().1.trim().trim_matches('"').to_string();
                lines[i] = format!("{:<24} = {}", key, value);
                found = true; break;
            }
        }
    }
    if !found { lines.insert(end, format!("{:<24} = {}", key, value)); }
    if dry { return Ok(old); }
    if let Some(p) = path.parent() { fs::create_dir_all(p).ok(); }
    let bak_dir = PathBuf::from("./backup");
    let _ = fs::create_dir_all(&bak_dir);
    let base = path.file_name().and_then(|s| s.to_str()).unwrap_or("config.txt");
    let bak = bak_dir.join(format!("{}.{}.bak", base, now_secs()));
    let _ = fs::copy(path, &bak);
    let _ = fs::copy(path, path.with_extension("bak"));
    let tmp = path.with_extension("tmp");
    let mut f = File::create(&tmp).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}: {}", tmp.display(), e)))?;
    for l in lines { writeln!(f, "{}", l).ok(); }
    f.flush().ok(); f.sync_all().ok(); drop(f);
    fs::rename(&tmp, path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("rename: {}", e)))?;
    Ok(old)
}

// ---------------- logging ----------------

struct Logger { dir: PathBuf, file: String, max: u64, redact: Vec<String>, json: bool, quiet: bool }
impl Logger {
    fn new(c: &Config, json: bool, quiet: bool) -> Logger {
        Logger {
            dir: PathBuf::from(c.get(None, "log_dir")),
            file: c.get(None, "log_file"),
            max: c.num(None, "log_rotate_mb") * 1024 * 1024,
            redact: vec![c.get(None, "password"), c.get(None, "password_env")],
            json, quiet,
        }
    }
    fn log(&self, level: &str, code: &str, host: &str, msg: &str) {
        let mut m = msg.to_string();
        if parse_bool(&self.redact.first().map(|s| s.as_str()).unwrap_or("false")) { /* no-op guard */ }
        for s in &self.redact { if !s.is_empty() { m = m.replace(s, "[REDACTED]"); } }
        let line = if self.json {
            format!("{{\"ts\":{},\"level\":\"{}\",\"code\":\"{}\",\"host\":\"{}\",\"msg\":\"{}\"}}", now_secs(), level, code, esc(host), esc(&m))
        } else { format!("{} {} [{}] [{}] {}", now_secs(), level, code, host, m) };
        if !self.quiet { println!("{}", line); }
        if self.dir.as_os_str().is_empty() { return; }
        let _ = fs::create_dir_all(&self.dir);
        let p = self.dir.join(&self.file);
        if let Ok(md) = fs::metadata(&p) { if md.len() > self.max { let _ = fs::rename(&p, p.with_extension("1")); } }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&p) { writeln!(f, "{}", line).ok(); }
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
    let addr = (host, port).to_socket_addrs().map_err(|e| AppError::new("E_PING_TIMEOUT", format!("resolve {}: {}", host, e)))?.next()
        .ok_or_else(|| AppError::new("E_PING_TIMEOUT", format!("no address for {}", host)))?;
    TcpStream::connect_timeout(&addr, Duration::from_secs(timeout.max(1)))
        .map_err(|e| AppError::new("E_PING_TIMEOUT", format!("{}:{}: {}", host, port, e)).retry())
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
    if !ver.starts_with(b"RFB ") { return Err(AppError::new("E_PROTO_HANDSHAKE", "not an RFB server")); }
    s.write_all(b"RFB 003.889\n").map_err(|e| AppError::new("E_PROTO_HANDSHAKE", format!("write version: {}", e)))?;
    s.flush().ok();
    let n = read_exact(&mut s, 1)?[0] as usize;
    let types = if n == 0 { Vec::new() } else { read_exact(&mut s, n)? };
    if auth == "ard30" {
        if !types.contains(&30) {
            return Err(AppError::new("E_AUTH_FAILED", "server does not offer ARD auth type 30").with(&addr, "use auth_type=none or a macOS host with ARD enabled"));
        }
        s.write_all(&[30]).ok(); s.flush().ok();
        ard_auth(&mut s, &c.get(Some(host), "username"), &get_password(c, host))?;
    } else if auth == "none" || auth.is_empty() {
        if !types.contains(&1) { return Err(AppError::new("E_AUTH_FAILED", "server does not offer None auth").with(&addr, "set auth_type=ard30 for macOS ARD")); }
        s.write_all(&[1]).ok(); s.flush().ok();
        let r = read_u32(&mut s)?;
        if r != 0 { return Err(AppError::new("E_AUTH_FAILED", format!("security result {}", r))); }
    } else {
        return Err(AppError::new("E_PROTO_UNSUPPORTED", format!("VNC auth_type {} is not implemented in v1", auth)).with(&addr, "supported: ard30, none"));
    }
    s.write_all(&[1]).ok(); s.flush().ok();
    let w = read_u16(&mut s)?; let h = read_u16(&mut s)?;
    let _pixfmt = read_exact(&mut s, 16)?;
    let nl = read_u32(&mut s)? as usize;
    if nl < 16 * 1024 * 1024 { let _ = read_exact(&mut s, nl)?; }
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
    let priv_key = (rng.next_u64() | 1) & 0x7fff_ffff_ffff_ffff;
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

fn vnc_set_format(v: &mut Vnc) -> R<()> {
    let pf = [24u8,24, 0,1, 0,255, 0,255, 0,255, 16,8,0, 0,0,0];
    let mut msg = vec![0u8,0,0,0]; msg.extend_from_slice(&pf);
    v.s.write_all(&msg).ok();
    let enc = [2u8,0,0,0, 0,1, 0,0,0,0];
    v.s.write_all(&enc).ok(); v.s.flush().ok();
    Ok(())
}

fn vnc_frame_request(v: &mut Vnc, inc: u8) -> R<()> {
    let x = 0u16; let y = 0u16;
    let mut m = vec![3u8, inc];
    m.extend_from_slice(&x.to_be_bytes()); m.extend_from_slice(&y.to_be_bytes());
    m.extend_from_slice(&v.w.to_be_bytes()); m.extend_from_slice(&v.h.to_be_bytes());
    v.s.write_all(&m).ok(); v.s.flush().ok(); Ok(())
}

fn vnc_read_frame(v: &mut Vnc) -> R<Vec<u8>> {
    let h = read_exact(&mut v.s, 4)?;
    if h[0] != 0 { return Err(AppError::new("E_PROTO_HANDSHAKE", "unexpected VNC message")); }
    let n = u16::from_be_bytes([h[2], h[3]]) as usize;
    let mut fb = vec![0u8; v.w as usize * v.h as usize * 3];
    for _ in 0..n {
        let r = read_exact(&mut v.s, 12)?;
        let x = u16::from_be_bytes([r[0],r[1]]) as usize;
        let y = u16::from_be_bytes([r[2],r[3]]) as usize;
        let rw = u16::from_be_bytes([r[4],r[5]]) as usize;
        let rh = u16::from_be_bytes([r[6],r[7]]) as usize;
        let enc = u32::from_be_bytes([r[8],r[9],r[10],r[11]]);
        let data = read_exact(&mut v.s, rw*rh*3)?;
        if enc == 0 {
            for row in 0..rh {
                let dy = y+row; if dy >= v.h as usize { break; }
                for col in 0..rw {
                    let dx = x+col; if dx >= v.w as usize { break; }
                    let src = (row*rw+col)*3;
                    let dst = (dy*v.w as usize+dx)*3;
                    fb[dst..dst+3].copy_from_slice(&data[src..src+3]);
                }
            }
        }
    }
    Ok(fb)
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
    let pass = get_password(c, h);
    let auth = c.get(Some(h), "auth_type").to_ascii_lowercase();
    if progress { println!("login {} via {} -> {}:{}", h.name, proto, host, port); }
    match proto.as_str() {
        "vnc" | "ard" | "rfb" | "proxmox" | "vmware" => {
            let mut v = vnc_open(c, h, &auth)?;
            let _ = &mut v;
        }
        "ssh" | "sftp" | "scp" | "kubectl" | "docker" => {
            let mut args: Vec<String> = vec!["-o".into(), "BatchMode=yes".into(), "-o".into(), format!("ConnectTimeout={}", c.secs(Some(h),"connect_timeout").max(1))];
            if !pass.is_empty() {
                args = vec!["-p".into(), pass.clone(), "ssh".into(), "-o".into(), "StrictHostKeyChecking=no".into()];
            } else if !c.get(Some(h), "ssh_key_path").is_empty() {
                args.push("-i".into()); args.push(expand_home(&c.get(Some(h), "ssh_key_path")));
            }
            args.push(format!("{}@{}", user, host));
            if proto == "sftp" || proto == "scp" { args.push("--".into()); args.push("true".into()); }
            else { args.push("true".into()); }
            run_command("ssh", &args, &host, progress)?;
        }
        "rdp" | "winrm" | "smb" => {
            let client = if Command::new("xfreerdp").arg("--version").stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok() { "xfreerdp" } else { "rdesktop" };
            let mut args = vec![format!("/v:{}", host), format!("/u:{}", user), format!("/p:{}", pass), "/cert:ignore".into()];
            if port != 3389 { args.push(format!("/port:{}", port)); }
            let delay = c.secs(Some(h), "disconnect_delay");
            let mut child = Command::new(client).args(&args).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
                .map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("{}: {}", client, e)).with(&host, "install freerdp or xfreerdp"))?;
            thread::sleep(Duration::from_secs(delay));
            let _ = child.kill(); let _ = child.wait();
        }
        "http" | "https" | "redfish" | "ipmi" | "ldap" | "snmp" => {
            let scheme = if proto == "http" { "http" } else { "https" };
            let url = format!("{}://{}:{}/", scheme, host, port);
            let mut args = vec!["-sS".into(), "-o".into(), "/dev/null".into(), "-w".into(), "%{http_code}".into()];
            if auth == "bearer" { args.push("-H".into()); args.push(format!("Authorization: Bearer {}", pass)); }
            else if !user.is_empty() { args.push("-u".into()); args.push(format!("{}:{}", user, pass)); }
            if !c.get(Some(h), "proxy").is_empty() { args.push("--proxy".into()); args.push(c.get(Some(h), "proxy")); }
            args.push(url);
            let out = Command::new("curl").args(&args).output()
                .map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("curl: {}", e)))?;
            if !out.status.success() { return Err(AppError::new("E_AUTH_FAILED", "curl failed").with(&host, "check url and credentials")); }
        }
        "telnet" | "serial" => {
            connect(&host, port, c.secs(Some(h), "connect_timeout").max(1))?;
        }
        "exec" => {
            let tpl = c.get(Some(h), "exec_command");
            if tpl.is_empty() { return Err(AppError::new("E_PROTO_UNSUPPORTED", "exec_command is empty")); }
            let cmd = tpl.replace("{host}", &host).replace("{port}", &port.to_string())
                .replace("{user}", &user).replace("{password}", &pass)
                .replace("{timeout}", &c.get(Some(h), "connect_timeout"));
            let st = Command::new("sh").arg("-c").arg(cmd).status()
                .map_err(|e| AppError::new("E_PROTO_UNSUPPORTED", format!("sh: {}", e)))?;
            if !st.success() { return Err(AppError::new("E_AUTH_FAILED", "exec command failed")); }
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

fn capture(c: &Config, h: &Host, progress: bool) -> R<()> {
    let dir = PathBuf::from(c.get(Some(h), "capture_path"));
    fs::create_dir_all(&dir).ok();
    let free = free_space(&dir)?;
    let pct = c.num(Some(h), "capture_free_space_percent");
    let configured = c.num(Some(h), "capture_max_mb") * 1024 * 1024;
    let max_bytes = if configured > 0 { configured.min(free.saturating_mul(pct.max(1)).min(free * 100) / 100) } else { free * pct.max(1) / 100 };
    if max_bytes < 1024 * 1024 { return Err(AppError::new("E_CAPTURE_DISK_LOW", "less than 1 MiB allowed for recording")); }
    let auth = c.get(Some(h), "auth_type");
    let mut v = vnc_open(c, h, &auth)?;
    vnc_set_format(&mut v)?;
    let stamp = now_secs();
    let name = format!("{}_{}_{}.mp4", h.name, stamp, v.w);
    let out = dir.join(name);
    let encoder = probe_encoder(c);
    let fps = c.num(Some(h), "capture_fps").max(1).min(120);
    let mut ff = Command::new(c.get(None, "ffmpeg_path"));
    ff.arg("-y").arg("-loglevel").arg("error").arg("-f").arg("rawvideo").arg("-pix_fmt").arg("rgb24")
        .arg("-s").arg(format!("{}x{}", v.w, v.h)).arg("-r").arg(fps.to_string()).arg("-i").arg("-")
        .arg("-c:v").arg(&encoder);
    if encoder == "libx264" { ff.arg("-preset").arg("ultrafast"); }
    if encoder == "mpeg4" { ff.arg("-q:v").arg("5"); }
    if c.get(Some(h), "capture_screenshot") == "true" { ff.arg("-frames:v").arg("1"); }
    ff.arg("-fs").arg(max_bytes.to_string()).arg(&out);
    let mut child = ff.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()
        .map_err(|e| AppError::new("E_FFMPEG", format!("spawn ffmpeg: {}", e)))?;
    let mut stdin = child.stdin.take().ok_or_else(|| AppError::new("E_FFMPEG", "no stdin"))?;
    let start = Instant::now();
    let max_secs = c.secs(Some(h), "capture_max_seconds");
    let static_secs = c.secs(Some(h), "capture_static_seconds");
    let check_mb = c.num(Some(h), "capture_check_every_mb").max(1);
    let mut written = 0u64; let mut next_check = check_mb * 1024 * 1024;
    let mut last_hash = 0u64; let mut same_since = Instant::now();
    v.s.set_read_timeout(Some(Duration::from_millis(50))).ok();
    let frame_delay = Duration::from_nanos(1_000_000_000 / fps);
    loop {
        let t = Instant::now();
        vnc_frame_request(&mut v, 0)?;
        let fb = vnc_read_frame(&mut v)?;
        let hh = fnv(&fb);
        if hh != last_hash { last_hash = hh; same_since = Instant::now(); }
        if stdin.write_all(&fb).is_err() { break; }
        written += fb.len() as u64;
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

fn resolve_addresses(name: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Ok(addrs) = (name, 0).to_socket_addrs() {
        for a in addrs { out.push(("dns".into(), a.ip().to_string())); }
    }
    if let Ok(o) = Command::new("tailscale").args(["ip", "-4"]).output() {
        for l in String::from_utf8_lossy(&o.stdout).lines() { if !l.trim().is_empty() { out.push(("tailscale".into(), l.trim().to_string())); } }
    }
    if let Ok(o) = Command::new("curl").args(["-sS", "--max-time", "3", "https://api.ipify.org"]).output() {
        let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
        if !s.is_empty() { out.push(("external".into(), s)); }
    }
    out
}

fn autologin(cfg_path: &Path, args: &[String], dry: bool, json: bool) -> R<()> {
    if args.len() < 4 { return Err(AppError::new("E_CONFIG_PARSE", "usage: autologin NAME PROTOCOL USER PASSWORD [PORT]")); }
    let name = &args[0]; let proto = &args[1]; let user = &args[2]; let pass = &args[3];
    let port = args.get(4).cloned().unwrap_or_else(|| default_port(proto).to_string());
    let adds = resolve_addresses(name);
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
    for (k, v, _) in SPECS { config_set_key(cfg_path, Some(name), k, v, false)?; }
    for (k, v) in pairs { config_set_key(cfg_path, Some(name), k, v, false)?; }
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
        "ssh"|"sftp"|"scp" => 22, "rdp"|"winrm"|"smb" => 3389,
        "http" => 80, "https"|"redfish"|"ipmi" => 443, "telnet" => 23,
        "ldap" => 389, "snmp" => 161, _ => 5900,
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
    let p = dir.join(format!("{}.state", h.name));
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
    let bak = path.with_extension("bak");
    if bak.exists() {
        fs::copy(&bak, path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("restore: {}", e)))?;
        println!("restored config from {}", bak.display());
    } else {
        fs::write(path, TEMPLATE).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("template: {}", e)))?;
        println!("recreated config from template for {}", hname);
    }
    Ok(())
}

// ---------------- web status ----------------

fn web_start(c: Arc<Config>, errors: Arc<Mutex<Vec<String>>>, start: Instant) -> R<()> {
    let bind = c.get(None, "web_bind"); let port = c.num(None, "web_port") as u16;
    let listener = TcpListener::bind((bind.as_str(), port))
        .map_err(|e| AppError::new("E_WEB_BIND", format!("{}:{}: {}", bind, port, e)))?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut s = stream;
            let mut buf = [0u8; 256]; let _ = s.read(&mut buf);
            let errs: Vec<String> = { errors.lock().unwrap().clone() };
            let body = format!("{{\"version\":\"{}\",\"uptime\":{},\"hosts\":{},\"errors\":[{}]}}",
                VERSION, start.elapsed().as_secs(), c.hosts.len(),
                errs.iter().map(|e| format!("\"{}\"", esc(e))).collect::<Vec<_>>().join(","));
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
            let _ = s.write_all(resp.as_bytes());
        }
    });
    Ok(())
}

// ---------------- service loop ----------------

struct HostState { last_up: Option<Instant>, pending: Option<Instant>, fails: u64, quarantined: bool }

fn service_run(c: &Config, logger: &Logger, progress: bool) -> R<()> {
    let mut cfg = c.clone();
    let errors: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let start = Instant::now();
    if cfg.flag(None, "web_enabled") {
        web_start(Arc::new(cfg.clone()), errors.clone(), start)?;
    }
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
                        errors.lock().unwrap().push(format!("{}:{}", h.name, e.code));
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
            if do_login_now {
                let mut ok = false;
                for i in 0..cfg.num(Some(&h), "retries").max(1) {
                    match do_login(&cfg, &h, progress) {
                        Ok(()) => { ok = true; break; }
                        Err(e) => {
                            logger.log("error", e.code, &h.name, &e.msg);
                            errors.lock().unwrap().push(format!("{}:{}", h.name, e.code));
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
                        if let Err(e) = capture(&cfg, &h, progress) { logger.log("error", e.code, &h.name, &e.msg); }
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
        ("vnc", "RFB, ARD type 30 or None auth, native Rust client"),
        ("ard", "alias of vnc with auth_type=ard30"),
        ("rfb", "alias of vnc"), ("proxmox", "alias of vnc for Proxmox console"),
        ("vmware", "alias of vnc for VMware console"),
        ("ssh", "system ssh client, password or key"),
        ("sftp", "ssh adapter with key interaction disabled"),
        ("scp", "ssh adapter with key interaction disabled"),
        ("rdp", "xfreerdp or rdesktop client"),
        ("winrm", "rdp adapter placeholder, needs external client"),
        ("smb", "rdp adapter placeholder, needs external client"),
        ("http", "curl GET auth probe"), ("https", "curl GET auth probe"),
        ("redfish", "https adapter for BMC"), ("ipmi", "https adapter for BMC"),
        ("ldap", "https adapter placeholder"), ("snmp", "https adapter placeholder"),
        ("telnet", "TCP connect probe"), ("serial", "TCP connect probe"),
        ("kubectl", "ssh adapter wrapper for CLI sessions"),
        ("docker", "ssh adapter wrapper for CLI sessions"),
        ("exec", "run exec_command template with {host} {port} {user} {password}"),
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
                "reload" => { let c = ensure_config(cfg_path)?; println!("reloaded {} hosts", c.hosts.len()); Ok(()) }
                "backup" | "restore" | "reset" => {
                    if sub == "backup" {
                        let d = PathBuf::from("./backup"); fs::create_dir_all(&d).ok();
                        let to = d.join(format!("config.{}.txt", now_secs()));
                        fs::copy(cfg_path, &to).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?;
                        println!("{}", to.display()); Ok(())
                    } else {
                        let src = rest.get(1).map(PathBuf::from).unwrap_or_else(|| cfg_path.with_extension("bak"));
                        if !src.exists() { return Err(AppError::new("E_CONFIG_WRITE", format!("{} missing", src.display()))); }
                        fs::copy(&src, cfg_path).map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?;
                        println!("restored from {}", src.display()); Ok(())
                    }
                }
                "audit" => {
                    let c = ensure_config(cfg_path)?;
                    for h in &c.hosts { let p = c.get(Some(h), "password"); if !p.is_empty() { println!("{}: password set in config; chmod 600 and .gitignore required", h.name); } }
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
                        let lock = ConfigLock::acquire(cfg_path, 10)?;
                        let text = fs::read_to_string(cfg_path)?;
                        let mut out = Vec::new(); let mut skip = false;
                        for l in text.lines() {
                            let t = l.trim();
                            if t.starts_with('[') && t.ends_with(']') { skip = t == format!("[host \"{}\"]", n); }
                            if !skip { out.push(l.to_string()); }
                        }
                        if !dry { fs::write(cfg_path, out.join("\n") + "\n").map_err(|e| AppError::new("E_CONFIG_WRITE", format!("{}", e)))?; }
                        drop(lock); println!("removed {}", n);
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
        "logout" => { println!("session state closed"); Ok(()) }
        "autologin" => autologin(cfg_path, rest, dry, json),
        "ping" => {
            let c = ensure_config(cfg_path)?;
            let n = rest.first().ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: ping NAME"))?;
            let h = c.host(n).ok_or_else(|| AppError::new("E_CONFIG_PARSE", format!("unknown host {}", n)))?;
            ping(&c, h)?; println!("{} reachable", n); Ok(())
        }
        "discover" => {
            let n = rest.first().ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: discover NAME"))?;
            for (m, a) in resolve_addresses(n) { println!("{:<12} {}", m, a); } Ok(())
        }
        "capture" => {
            let c = ensure_config(cfg_path)?;
            let sub = rest.first().map(|s| s.as_str()).unwrap_or("status");
            match sub {
                "start" => {
                    let n = rest.get(1).ok_or_else(|| AppError::new("E_CONFIG_PARSE", "usage: capture start NAME"))?;
                    let h = c.host(n).ok_or_else(|| AppError::new("E_CONFIG_PARSE", format!("unknown host {}", n)))?;
                    capture(&c, h, progress || verbose)
                }
                "stop" => { println!("capture stops when its limit is reached"); Ok(()) }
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
    if cfg!(target_os = "macos") {
        let home = env::var("HOME").unwrap_or_default();
        let dir = PathBuf::from(format!("{}/Library/LaunchAgents", home));
        let plist = dir.join("com.diesel7044.autoremotelogin.plist");
        let body = format!(r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>Label</key><string>com.diesel7044.autoremotelogin</string>
<key>ProgramArguments</key><array><string>{}</string><string>--config</string><string>{}</string><string>service</string><string>run</string></array>
<key>RunAtLoad</key><true/><key>KeepAlive</key><true/><key>StandardErrorPath</key><string>/tmp/autoremotelogin.err</string>
<key>StandardOutPath</key><string>/tmp/autoremotelogin.out</string></dict></plist>
"#, exe.display(), cfg);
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
