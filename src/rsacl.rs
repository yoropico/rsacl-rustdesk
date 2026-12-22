//! rsacl: RS Automation's in-house remote-assistance build of RustDesk (`rsacl-ra.exe`).
//!
//! Everything the fork adds lives here, so upstream merges touch only a few call sites:
//! - `apply_settings` fills RustDesk's own settings maps at start (the maps a signed custom client fills in
//!   `common.rs::read_custom_client_advanced_settings`, without the signature check): our server and key,
//!   click-only approval with no password, the permitted features, and hidden settings pages.
//! - `no_inbound` keeps the controlled side from listening for peers (TCP/UDP/IPv6 punch, WebRTC, direct
//!   access), so Windows Defender Firewall never asks about the exe and every session goes through the relay.
//! - In the employee's portable run (`enter`), a worker reports the registered RustDesk ID to acl and keeps the
//!   state the Flutter `RsaclPage` shows (Main / Connected artboards of the 1안 design); `get_common` and
//!   `set_common` carry that state over the existing `main_get_common` / `main_set_common` bridge calls.
//! - The same build is packed a second time as the dealer edition (`Edition::Dealer`, `rsa-support.exe`) for PCs
//!   outside the company: no acl call at all, and the card shows the RustDesk ID itself.

pub mod acl;

pub use acl::{valid_id, Reply, RsaclError};
use hbb_common::config;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use hbb_common::{log, serde_json};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};
use std::{path::PathBuf, sync::OnceLock};

/// The in-house RustDesk server (infra-cmdb `sys/RUSTDESK`), rendezvous and relay.
pub const SERVER: &str = "rd.rsautomation.co.kr";
/// The server's public key (a public value; the server enforces it with `-k _`).
pub const KEY: &str = "SdU39Df9+bDXWTK2uzsifq9hU6MEqJqnaAPQP7Mmo4s=";
/// rs-acl's RustDesk API: the controlled side posts its connection audits to `<API>/api/audit/conn` and its
/// heartbeat to `<API>/api/heartbeat`. Without it RustDesk derives `http://rd.rsautomation.co.kr:21114`,
/// where nothing answers.
pub const API: &str = "https://acl.rsautomation.co.kr/rd";

/// The dealer edition's exe inside its package. The packer (`libs/portable`) extracts a package to
/// `%LOCALAPPDATA%\<this name's stem>` and starts it under this name whatever the downloaded file is called, so
/// one name is both the edition's marker and its own folder, in every process the exe starts.
pub const DEALER_EXE: &str = "rsa-support.exe";
/// The dealer edition's app name: RustDesk names its config folder, IPC pipe and processes after it (`DEALER_EXE`
/// is its lower case). Windows builds refuse an IPC peer with another exe path, so under the name `RustDesk` the
/// dealer edition would get no ID on a PC where the official RustDesk is installed or open.
const DEALER_APP_NAME: &str = "RSA-Support";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    /// `rsacl-ra.exe`: an employee's PC inside the company, with a 접수 번호 from acl.
    Employee,
    /// `rsa-support.exe`: a dealer's PC outside the company, which cannot reach acl.
    Dealer,
}

impl Edition {
    fn of_exe(path: &str) -> Self {
        let name = path.rsplit(['\\', '/']).next().unwrap_or_default();
        if name.eq_ignore_ascii_case(DEALER_EXE) {
            Edition::Dealer
        } else {
            Edition::Employee
        }
    }

    /// The title `RsaclPage` gives its window (`rsacl-title`); a second run finds the first by it.
    fn window_title(self) -> &'static str {
        match self {
            Edition::Employee => "원격 지원 요청",
            Edition::Dealer => "RS오토메이션 원격 지원",
        }
    }

    /// The named mutex that keeps one run per user session.
    fn instance_lock(self) -> &'static str {
        match self {
            Edition::Employee => "Local\\rsacl-ra-employee-window",
            Edition::Dealer => "Local\\rsacl-ra-dealer-window",
        }
    }
}

pub fn edition() -> Edition {
    static EDITION: OnceLock<Edition> = OnceLock::new();
    *EDITION.get_or_init(|| {
        std::env::current_exe().map_or(Edition::Employee, |p| Edition::of_exe(&p.to_string_lossy()))
    })
}

/// Override settings: the user cannot change these (rs-acl plan, Global Constraints).
pub const OVERRIDE_SETTINGS: &[(&str, &str)] = &[
    ("custom-rendezvous-server", SERVER),
    ("relay-server", SERVER),
    ("key", KEY),
    ("api-server", API),
    // No password: only the accept click lets a helper in.
    ("approve-mode", "click"),
    ("verification-method", "use-permanent-password"),
    // Screen, keyboard and mouse, file transfer and clipboard only. A stored "full" or "view" access mode would
    // outrank every enable-* below.
    ("access-mode", "custom"),
    ("enable-keyboard", "Y"),
    ("enable-file-transfer", "Y"),
    ("enable-clipboard", "Y"),
    ("enable-file-copy-paste", "Y"),
    ("enable-audio", "N"),
    ("enable-tunnel", "N"),
    ("enable-terminal", "N"),
    ("enable-remote-restart", "N"),
    ("enable-remote-printer", "N"),
    ("enable-camera", "N"),
    ("enable-privacy-mode", "N"),
    ("enable-block-input", "N"),
    ("enable-record-session", "N"),
    ("enable-lan-discovery", "N"),
    // No listening socket (see `no_inbound`): direct IP access stays off.
    ("direct-server", "N"),
];

/// Built-in settings: settings pages the employee must not see, so a removed feature cannot come back.
pub const BUILTIN_SETTINGS: &[(&str, &str)] = &[
    ("hide-security-settings", "Y"),
    ("hide-network-settings", "Y"),
    ("hide-server-settings", "Y"),
    ("hide-proxy-settings", "Y"),
    ("hide-websocket-settings", "Y"),
    ("hide-remote-printer-settings", "Y"),
    ("hide-help-cards", "Y"),
    ("hide-powered-by-me", "Y"),
    ("hide-recording-button", "Y"),
    // The accept window keeps 수락 and 취소. "수락 및 권한 상승" asks the employee, a standard user, for an
    // administrator's password in a UAC prompt the helper cannot see; it only confuses.
    ("hide-elevate-button-in-accept-window", "Y"),
];

/// Hard settings: `disable-tcp-listen` makes the controlled side relay instead of listening for a TCP punch.
pub const HARD_SETTINGS: &[(&str, &str)] = &[("disable-tcp-listen", "Y")];

/// What the dealer edition sets differently, on top of the three lists above.
const DEALER_OVERRIDE_SETTINGS: &[(&str, &str)] = &[("api-server", "")];
const DEALER_BUILTIN_SETTINGS: &[(&str, &str)] = &[
    // No API server at all: heartbeat, sysinfo and audits are not posted. An empty `api-server` alone makes
    // RustDesk derive `http://rd.rsautomation.co.kr:21114`. The rendezvous server ignores the flag.
    ("register-device", "N"),
    // A dealer often administers the PC, and the official exe offers "수락 및 권한 상승" too.
    ("hide-elevate-button-in-accept-window", "N"),
];
const DEALER_HARD_SETTINGS: &[(&str, &str)] = &[
    // A file name ending in `install.exe` must not install it.
    ("disable-installation", "Y"),
];

/// Fill RustDesk's settings maps. Called at the end of `load_custom_client`, in every process of the exe
/// (main window, connection manager, installed service), so they all agree.
pub fn apply_settings() {
    if edition() == Edition::Dealer {
        *config::APP_NAME.write().unwrap() = DEALER_APP_NAME.to_owned();
    }
    apply_settings_for(edition());
}

fn apply_settings_for(edition: Edition) {
    let (dealer_override, dealer_builtin, dealer_hard) = match edition {
        Edition::Employee => (&[][..], &[][..], &[][..]),
        Edition::Dealer => (DEALER_OVERRIDE_SETTINGS, DEALER_BUILTIN_SETTINGS, DEALER_HARD_SETTINGS),
    };
    // RustDesk reads a server and key out of the downloaded file's name, which the packer passes on in this
    // variable. Our file's name means nothing, so nobody can point our signed exe at another server.
    #[cfg(windows)]
    std::env::set_var(crate::common::PORTABLE_APPNAME_RUNTIME_ENV_KEY, "rsacl.exe");
    {
        let mut m = config::OVERWRITE_SETTINGS.write().unwrap();
        for (k, v) in OVERRIDE_SETTINGS.iter().chain(dealer_override) {
            m.insert((*k).to_owned(), (*v).to_owned());
        }
    }
    {
        let mut m = config::BUILTIN_SETTINGS.write().unwrap();
        for (k, v) in BUILTIN_SETTINGS.iter().chain(dealer_builtin) {
            m.insert((*k).to_owned(), (*v).to_owned());
        }
    }
    let mut m = config::HARD_SETTINGS.write().unwrap();
    for (k, v) in HARD_SETTINGS.iter().chain(dealer_hard) {
        m.insert((*k).to_owned(), (*v).to_owned());
    }
}

/// The controlled side never waits for an inbound peer: punch requests (TCP, UDP, IPv6), LAN fetches and
/// WebRTC offers are all answered through the relay. A listening socket is what made Windows Defender
/// Firewall ask about `rustdesk.exe` on both test PCs, and on RS-OP-KPMG its alert hid the accept window.
#[inline]
pub fn no_inbound() -> bool {
    true
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// The PC key (first of `%ProgramFiles%\rsacl-ra\key`, `%LOCALAPPDATA%\rsacl-ra\key`, else a new one written
/// to the latter). Empty when no key can be read or written; the caller reports that.
pub fn pc_key() -> String {
    pc_key_result().unwrap_or_default()
}

fn pc_key_result() -> std::io::Result<String> {
    let local = env_dir("LOCALAPPDATA").ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::NotFound, "LOCALAPPDATA is not set")
    })?;
    acl::pc_key_in(env_dir("ProgramFiles").as_deref(), &local)
}

/// The PC name acl registers: `COMPUTERNAME`.
pub fn pc_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// `POST ra/request` for this PC with RustDesk ID `id`.
pub fn request(id: &str) -> Result<Reply, RsaclError> {
    acl::request_at(&acl::base_url(), &pc_key(), &pc_name(), id)
}

/// `POST ra/withdraw` for this PC. Errors are logged only: the request also expires on its own.
pub fn withdraw() {
    withdraw_within(acl::TIMEOUT);
}

fn withdraw_within(timeout: std::time::Duration) {
    withdraw_as(edition(), timeout);
}

fn withdraw_as(edition: Edition, timeout: std::time::Duration) {
    // The dealer edition opened no request, and `pc_key` would write a key file.
    if edition == Edition::Dealer {
        return;
    }
    let key = pc_key();
    if key.is_empty() {
        return;
    }
    if let Err(e) = acl::withdraw_at(&acl::base_url(), &key, timeout) {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        log::warn!("rsacl: withdraw failed: {e:?}");
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let _ = e;
    }
}

/// The employee-facing text for a failed request, in the wording of the retired `ra/rsacl-ra.ps1`.
pub fn error_text(e: &RsaclError, pc: &str) -> String {
    match e {
        RsaclError::Offline => format!(
            "회사 서버에 연결하지 못했습니다.\n\n회사 네트워크나 VPN에 연결되어 있는지 확인한 뒤 [원격 지원 요청]을 다시 누르세요. \
             계속 안 되면 전산 담당자에게 이 창을 보여 주세요.\n\n{pc} · 서버 응답 없음"
        ),
        RsaclError::Refused => format!(
            "이 PC는 원격 지원을 요청할 수 없습니다.\n\n등록된 정보와 맞지 않습니다(IP가 바뀐 경우 등). \
             전산 담당자에게 이 창을 보여 주세요.\n\n{pc} · 요청 거절"
        ),
        RsaclError::Server(code) => format!(
            "원격 지원 요청을 보내지 못했습니다.\n\n잠시 뒤 [원격 지원 요청]을 다시 누르세요. \
             계속 안 되면 전산 담당자에게 이 창을 보여 주세요.\n\n{pc} · 서버 오류 {code}"
        ),
    }
}

/// The dealer edition's error card: no connection number yet.
fn dealer_error_text(pc: &str) -> String {
    format!(
        "연결 번호를 받지 못했습니다.\n\n인터넷에 연결되어 있는지 확인해 주세요.\n연결되면 번호가 자동으로 나타납니다.\n\n\
         계속 안 되면 RS오토메이션 담당자에게 알려 주세요.\n\n{pc} · 서버 응답 없음"
    )
}

fn other_error_text(message: &str) -> String {
    format!(
        "원격 지원 요청을 보내지 못했습니다.\n\n{message}\n\n계속 안 되면 전산 담당자에게 이 창을 보여 주세요."
    )
}

// ---------------------------------------------------------------- employee window (desktop)

/// What the employee window shows.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// "번호를 받는 중…": the ID is not registered yet, or acl has not answered.
    Wait,
    /// Main artboard: 접수 번호, waiting for a helper.
    Ready,
    /// Connected artboard: a helper is connected.
    Connected,
    /// No number: the request failed.
    Error,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone)]
pub struct State {
    pub phase: Phase,
    pub number: String,
    pub until: String,
    pub target: String,
    pub helper: String,
    pub error: String,
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl State {
    fn to_json(&self, edition: Edition) -> String {
        let phase = match self.phase {
            Phase::Wait => "wait",
            Phase::Ready => "ready",
            Phase::Connected => "connected",
            Phase::Error => "error",
        };
        serde_json::json!({
            "edition": if edition == Edition::Dealer { "dealer" } else { "employee" },
            "phase": phase,
            "number": self.number,
            "until": self.until,
            "target": self.target,
            "helper": self.helper,
            "error": self.error,
        })
        .to_string()
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
lazy_static::lazy_static! {
    static ref STATE: Mutex<State> = Mutex::new(State {
        phase: Phase::Wait,
        number: String::new(),
        until: String::new(),
        target: pc_name(),
        helper: String::new(),
        error: String::new(),
    });
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
static ACTIVE: AtomicBool = AtomicBool::new(false);
#[cfg(not(any(target_os = "android", target_os = "ios")))]
static QUITTING: AtomicBool = AtomicBool::new(false);

/// Whether the employee asked to end support (connection.rs then closes sessions with a plain reason).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn is_ending() -> bool {
    QUITTING.load(Ordering::SeqCst)
}

/// Whether this process is the employee's portable run, which shows `RsaclPage` instead of RustDesk's main
/// window.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn is_active() -> bool {
    ACTIVE.load(Ordering::SeqCst)
}

/// Called by `core_main` for a start with no arguments. Returns false when this run must end at once
/// because the user's first run is still open (its window was brought forward and nothing was sent).
/// A start of the installed copy (a helper's PC) keeps RustDesk's own window.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn enter() -> bool {
    #[cfg(windows)]
    {
        if crate::platform::is_cur_exe_the_installed() {
            return true;
        }
        let edition = edition();
        if !win::single_instance(edition.instance_lock()) {
            win::focus_first(edition.window_title());
            return false;
        }
        ACTIVE.store(true, Ordering::SeqCst);
        if edition == Edition::Dealer {
            if let Some(id) = dealer_id(&config::Config::get_id()) {
                config::Config::set_id(&id);
            }
            std::thread::spawn(dealer_worker);
            return true;
        }
        std::thread::spawn(worker);
        win::watch_session_end();
    }
    true
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn set_state(f: impl FnOnce(&mut State)) {
    f(&mut STATE.lock().unwrap());
}

/// The helpers connected now, by the name their RustDesk sent (shown in the accept window too).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn connected_helpers() -> Vec<String> {
    let mut names: Vec<String> = crate::server::AUTHED_CONNS
        .lock()
        .unwrap()
        .iter()
        .map(|c| c.session_key.name().to_owned())
        .collect();
    names.dedup();
    names
}

/// The ID registered on our server, or None while it is not (yet) registered.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn registered_id() -> Option<String> {
    if crate::ui_interface::get_connect_status().status_num != 1 {
        return None;
    }
    let id: String = crate::ipc::get_id();
    valid_id(&id).then_some(id)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn worker() {
    use std::time::Duration;
    crate::ui_interface::start_option_status_sync();
    let pc = pc_name();
    let mut reported: Option<String> = None;
    loop {
        if QUITTING.load(Ordering::SeqCst) {
            return;
        }
        let helpers = connected_helpers();
        if !helpers.is_empty() {
            set_state(|s| {
                if s.phase == Phase::Ready || s.phase == Phase::Connected {
                    s.phase = Phase::Connected;
                    s.helper = helpers.join(", ");
                }
            });
        } else {
            set_state(|s| {
                if s.phase == Phase::Connected {
                    s.phase = Phase::Ready;
                    s.helper.clear();
                }
            });
        }
        // Report only a registered ID, once, and again only if the server gave the PC another one.
        if let Some(id) = registered_id() {
            if reported.as_deref() != Some(id.as_str()) && STATE.lock().unwrap().phase != Phase::Error {
                reported = Some(id.clone());
                if pc_key().is_empty() {
                    let msg = pc_key_result()
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_default();
                    set_state(|s| {
                        s.phase = Phase::Error;
                        s.error = other_error_text(&msg);
                    });
                    continue;
                }
                match request(&id) {
                    Ok(r) => {
                        log::info!("rsacl: request {} open for {}", r.number, r.target);
                        let until = acl::until_kst(hbb_common::chrono::Utc::now(), r.expires_in_minutes);
                        set_state(|s| {
                            if s.phase != Phase::Connected {
                                s.phase = Phase::Ready;
                            }
                            s.number = r.number;
                            s.until = until;
                            s.target = r.target;
                        });
                    }
                    Err(e) => {
                        log::warn!("rsacl: request failed: {e:?}");
                        set_state(|s| {
                            s.phase = Phase::Error;
                            s.error = error_text(&e, &pc);
                        });
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// The dealer edition's own 9-digit ID, or None when `current` already is one. RustDesk derives an ID from the MAC
/// address (29 bits), so beside the official RustDesk both would register one ID with two keys and break each
/// other; an ID above that range is nobody's derived one.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn dealer_id(current: &str) -> Option<String> {
    use hbb_common::rand::Rng;
    const DERIVED_END: u32 = 1 << 29;
    let derived = current.parse::<u32>().map_or(true, |id| id < DERIVED_END);
    derived.then(|| {
        hbb_common::rand::thread_rng()
            .gen_range(DERIVED_END..1_000_000_000)
            .to_string()
    })
}

/// How long the dealer's PC may stay unregistered before the card asks to check the internet connection.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const DEALER_OFFLINE: std::time::Duration = std::time::Duration::from_secs(20);

/// The dealer edition's worker: the card follows the ID's registration and the connected helpers, nothing else.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn dealer_worker() {
    use std::time::{Duration, Instant};
    crate::ui_interface::start_option_status_sync();
    let mut last_online = Instant::now();
    while !QUITTING.load(Ordering::SeqCst) {
        let id = registered_id();
        if id.is_some() {
            last_online = Instant::now();
        }
        let helpers = connected_helpers();
        set_state(|s| {
            let before = s.phase.clone();
            dealer_step(s, id, &helpers, last_online.elapsed());
            if s.phase != before {
                log::info!("rsacl: dealer card {:?}, ID {}", s.phase, s.number);
            }
        });
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// `id` is the ID while it is registered, `offline` how long it has not been.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn dealer_step(s: &mut State, id: Option<String>, helpers: &[String], offline: std::time::Duration) {
    let online = id.is_some();
    if let Some(id) = id {
        s.number = id;
    }
    s.helper = helpers.join(", ");
    s.phase = if !helpers.is_empty() {
        Phase::Connected
    } else if !online && offline >= DEALER_OFFLINE {
        s.error = dealer_error_text(&s.target);
        Phase::Error
    } else if s.number.is_empty() {
        Phase::Wait
    } else {
        Phase::Ready
    };
}

/// 닫기 and 지원 끝내기, step one: withdraw the request, end every session and close the connection manager.
/// Runs on the caller's thread and returns, so the page can then close its window and the process ends the
/// normal way (the first build called `exit` from a background thread, and on RS-OP-KPMG the process stayed
/// with the request open). A watchdog terminates the process 10 s after the request whatever happens.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn end_support() {
    use std::time::Duration;
    if QUITTING.swap(true, Ordering::SeqCst) {
        log::info!("rsacl: end requested again");
        return;
    }
    log::info!("rsacl: end requested");
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(10));
        log::warn!("rsacl: still running 10 s after the end request, terminating");
        terminate();
    });
    withdraw_within(Duration::from_secs(3));
    log::info!("rsacl: withdraw done");
    let conns: Vec<_> = crate::server::AUTHED_CONNS
        .lock()
        .unwrap()
        .iter()
        .map(|c| c.sender.clone())
        .collect();
    let n = conns.len();
    for tx in conns {
        tx.send(crate::ipc::Data::Close).ok();
    }
    std::thread::sleep(Duration::from_millis(300));
    let mut children = std::mem::take(&mut *crate::server::CHILD_PROCESS.lock().unwrap());
    for c in children.iter_mut() {
        c.kill().ok();
    }
    log::info!(
        "rsacl: {n} session(s) closed, {} child process(es) ended",
        children.len()
    );
}

/// End this process at once, without running exit handlers.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn terminate() -> ! {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::exit(0)
}

/// `main_get_common` keys: `rsacl-mode` ("Y" in the employee's or dealer's run), `rsacl-title` (its window's
/// title), `rsacl-state` (JSON for RsaclPage) and `rsacl-quit` (runs `end_support`, answers "ok" when done; the
/// page then closes its window).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn get_common(key: &str) -> Option<String> {
    match key {
        "rsacl-mode" => Some(if is_active() { "Y" } else { "N" }.to_owned()),
        "rsacl-title" => Some(edition().window_title().to_owned()),
        "rsacl-state" => Some(STATE.lock().unwrap().to_json(edition())),
        "rsacl-quit" => {
            if is_active() {
                end_support();
            }
            Some("ok".to_owned())
        }
        _ => None,
    }
}

/// `main_set_common` key `rsacl-quit`: the same end without an answer, then the process is terminated.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn set_common(key: &str, _value: &str) -> bool {
    match key {
        "rsacl-quit" => {
            if is_active() {
                std::thread::spawn(|| {
                    end_support();
                    terminate();
                });
            }
            true
        }
        _ => false,
    }
}

#[cfg(windows)]
mod win {
    use std::{ffi::OsStr, os::windows::ffi::OsStrExt, ptr::null_mut};
    use winapi::{
        shared::{
            minwindef::{LPARAM, LRESULT, TRUE, UINT, WPARAM},
            windef::HWND,
        },
        um::{synchapi::CreateMutexW, winuser::*},
    };

    const FLUTTER_WINDOW_CLASS: &str = "FLUTTER_RUNNER_WIN32_WINDOW";
    const ERROR_ALREADY_EXISTS: i32 = 183;

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s).encode_wide().chain(Some(0)).collect()
    }

    /// One run per user session: a session-local named mutex, held for the life of the process.
    pub fn single_instance(lock: &str) -> bool {
        let name = wide(lock);
        let h = unsafe { CreateMutexW(null_mut(), TRUE, name.as_ptr()) };
        let existed = std::io::Error::last_os_error().raw_os_error() == Some(ERROR_ALREADY_EXISTS);
        !h.is_null() && !existed
    }

    /// Bring the first run's window forward (this process was started by the user, so it may).
    pub fn focus_first(title: &str) {
        let class = wide(FLUTTER_WINDOW_CLASS);
        let title = wide(title);
        unsafe {
            let hwnd = FindWindowW(class.as_ptr(), title.as_ptr());
            if !hwnd.is_null() {
                ShowWindow(hwnd, if IsIconic(hwnd) != 0 { SW_RESTORE } else { SW_SHOW });
                SetForegroundWindow(hwnd);
            }
        }
    }

    unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_QUERYENDSESSION => TRUE as LRESULT,
            WM_ENDSESSION => {
                // Logoff or shutdown: the process ends without a window close, so withdraw here. Windows
                // waits only a few seconds, hence the short timeout.
                if wparam != 0 {
                    super::withdraw_within(std::time::Duration::from_secs(3));
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    /// A hidden top-level window (message-only windows get no WM_ENDSESSION) on its own thread.
    pub fn watch_session_end() {
        std::thread::spawn(|| unsafe {
            let class = wide("rsacl-ra-session-watch");
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(wnd_proc);
            wc.lpszClassName = class.as_ptr();
            if RegisterClassW(&wc) == 0 {
                return;
            }
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hbb_common::{config::Config, password_security};
    use std::{sync::MutexGuard, time::Duration};

    /// The settings maps are global: one test at a time, each starting from empty maps.
    fn apply(edition: Edition) -> MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        config::OVERWRITE_SETTINGS.write().unwrap().clear();
        config::BUILTIN_SETTINGS.write().unwrap().clear();
        config::HARD_SETTINGS.write().unwrap().clear();
        apply_settings_for(edition);
        guard
    }

    #[test]
    fn settings_have_every_option() {
        let _settings = apply(Edition::Employee);
        for (k, v) in OVERRIDE_SETTINGS {
            assert_eq!(Config::get_option(k), *v, "{k}");
        }
        assert_eq!(Config::get_option("custom-rendezvous-server"), "rd.rsautomation.co.kr");
        assert_eq!(Config::get_option("relay-server"), "rd.rsautomation.co.kr");
        assert_eq!(Config::get_option("key"), "SdU39Df9+bDXWTK2uzsifq9hU6MEqJqnaAPQP7Mmo4s=");
        for k in [
            "enable-keyboard",
            "enable-file-transfer",
            "enable-clipboard",
            "enable-file-copy-paste",
        ] {
            assert_eq!(Config::get_option(k), "Y", "{k}");
        }
        for k in [
            "enable-audio",
            "enable-tunnel",
            "enable-terminal",
            "enable-remote-restart",
            "enable-remote-printer",
            "enable-camera",
            "enable-privacy-mode",
            "enable-block-input",
            "enable-record-session",
            "enable-lan-discovery",
            "direct-server",
        ] {
            assert_eq!(Config::get_option(k), "N", "{k}");
        }
        for k in [
            "hide-security-settings",
            "hide-network-settings",
            "hide-server-settings",
            "hide-proxy-settings",
            "hide-websocket-settings",
            "hide-remote-printer-settings",
            "hide-help-cards",
            "hide-powered-by-me",
            "hide-recording-button",
            "hide-elevate-button-in-accept-window",
        ] {
            assert_eq!(crate::common::get_builtin_option(k), "Y", "{k}");
        }
        assert!(config::is_disable_tcp_listen());
        // The user cannot change an override setting.
        Config::set_option("approve-mode".to_owned(), "password".to_owned());
        assert_eq!(Config::get_option("approve-mode"), "click");
    }

    #[test]
    fn no_password_mode() {
        let _settings = apply(Edition::Employee);
        assert_eq!(password_security::approve_mode(), password_security::ApproveMode::Click);
        assert!(!password_security::temporary_enabled());
    }

    #[test]
    fn rendezvous_server_is_ours() {
        let _settings = apply(Edition::Employee);
        assert_eq!(Config::get_rendezvous_server(), "rd.rsautomation.co.kr:21116");
        assert!(no_inbound());
    }

    #[test]
    fn audits_go_to_rs_acl() {
        let _settings = apply(Edition::Employee);
        let api = || Config::get_option("api-server");
        let custom = || Config::get_option("custom-rendezvous-server");
        assert_eq!(crate::common::get_api_server(api(), custom()), "https://acl.rsautomation.co.kr/rd");
        assert!(!crate::common::is_public(&api()));
        assert_eq!(
            crate::common::get_audit_server(api(), custom(), "conn".to_owned()),
            "https://acl.rsautomation.co.kr/rd/api/audit/conn"
        );
        // The user cannot point the audits elsewhere.
        Config::set_option("api-server".to_owned(), "https://example.com".to_owned());
        assert_eq!(api(), API);
    }

    #[test]
    fn error_texts_name_the_pc() {
        let t = error_text(&RsaclError::Refused, "RS-OP-KPMG");
        assert!(t.starts_with("이 PC는 원격 지원을 요청할 수 없습니다."));
        assert!(t.ends_with("RS-OP-KPMG · 요청 거절"));
        assert!(error_text(&RsaclError::Server(429), "PC").ends_with("PC · 서버 오류 429"));
        assert!(error_text(&RsaclError::Offline, "PC").ends_with("PC · 서버 응답 없음"));
    }

    #[test]
    fn edition_follows_the_packed_exe() {
        let of = Edition::of_exe;
        assert_eq!(of(r"C:\Users\kim\AppData\Local\rsa-support\rsa-support.exe"), Edition::Dealer);
        assert_eq!(of(r"C:\Users\kim\AppData\Local\rsa-support\RSA-Support.EXE"), Edition::Dealer);
        assert_eq!(of(r"C:\Users\kim\AppData\Local\rustdesk\rustdesk.exe"), Edition::Employee);
        assert_eq!(of(r"C:\Program Files\RustDesk\RustDesk.exe"), Edition::Employee);
        // The folder alone is not the marker.
        assert_eq!(of(r"C:\rsa-support.exe\rustdesk.exe"), Edition::Employee);
        // This test binary is neither: the employee edition is the default.
        assert_eq!(edition(), Edition::Employee);
        assert_ne!(Edition::Dealer.window_title(), Edition::Employee.window_title());
        assert_ne!(Edition::Dealer.instance_lock(), Edition::Employee.instance_lock());
    }

    #[test]
    fn dealer_has_its_own_id() {
        assert_eq!(format!("{}.exe", DEALER_APP_NAME.to_lowercase()), DEALER_EXE);
        for derived in ["", "16824222", "157690666", "536870911"] {
            let id = dealer_id(derived).unwrap();
            assert_eq!(id.len(), 9);
            assert_eq!(dealer_id(&id), None, "{id} is kept at the next start");
        }
        // What RustDesk picks itself when the server refuses an ID.
        assert_eq!(dealer_id("1234567890"), None);
    }

    #[test]
    fn dealer_settings_keep_the_access_rules() {
        let _settings = apply(Edition::Dealer);
        for (k, v) in OVERRIDE_SETTINGS.iter().filter(|(k, _)| *k != "api-server") {
            assert_eq!(Config::get_option(k), *v, "{k}");
        }
        assert_eq!(Config::get_option("access-mode"), "custom");
        assert_eq!(password_security::approve_mode(), password_security::ApproveMode::Click);
        assert!(config::is_disable_tcp_listen());
        assert!(config::is_disable_installation());
        assert_eq!(crate::common::get_builtin_option("hide-elevate-button-in-accept-window"), "N");
        assert_eq!(crate::common::get_builtin_option("hide-security-settings"), "Y");
    }

    #[test]
    fn dealer_posts_no_heartbeat_and_no_audit() {
        let _settings = apply(Edition::Dealer);
        let api = || Config::get_option("api-server");
        let custom = || Config::get_option("custom-rendezvous-server");
        assert_eq!(crate::common::get_api_server(api(), custom()), "");
        for typ in ["conn", "file", "alarm"] {
            assert_eq!(crate::common::get_audit_server(api(), custom(), typ.to_owned()), "");
        }
    }

    #[cfg(windows)]
    fn file_name_names_no_server(edition: Edition) {
        // The variable is set only while the settings lock is held: other tests read the API server through it.
        let _settings = apply(edition);
        std::env::set_var(
            crate::common::PORTABLE_APPNAME_RUNTIME_ENV_KEY,
            "rsa-support-host=evil.example,key=abc,api=https://evil.example.exe",
        );
        assert!(crate::platform::windows::get_license_from_exe_name().is_ok());
        apply_settings_for(edition);
        assert!(crate::platform::windows::get_license_from_exe_name().is_err());
        assert_eq!(Config::get_rendezvous_server(), "rd.rsautomation.co.kr:21116");
    }

    #[cfg(windows)]
    #[test]
    fn dealer_file_name_names_no_server() {
        file_name_names_no_server(Edition::Dealer);
    }

    #[cfg(windows)]
    #[test]
    fn employee_file_name_names_no_server() {
        file_name_names_no_server(Edition::Employee);
    }

    #[test]
    fn employee_keeps_the_access_rules_over_a_stored_mode() {
        let _settings = apply(Edition::Employee);
        config::OVERWRITE_SETTINGS.write().unwrap().clear();
        Config::set_option("access-mode".to_owned(), "full".to_owned());
        assert_eq!(Config::get_option("access-mode"), "full");
        apply_settings_for(Edition::Employee);
        assert_eq!(Config::get_option("access-mode"), "custom");
        assert_eq!(Config::get_option("enable-audio"), "N");
        // Removes the stored value again.
        Config::set_option("access-mode".to_owned(), String::new());
    }

    #[test]
    fn dealer_calls_no_acl() {
        let _env = acl::tests::ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rsacl-test-dealer-{}", acl::new_key()));
        std::fs::create_dir_all(&dir).unwrap();
        let acl = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        acl.set_nonblocking(true).unwrap();
        let saved = std::env::var_os("LOCALAPPDATA");
        std::env::set_var("LOCALAPPDATA", &dir);
        std::env::set_var("RSACL_RA_BASE", format!("http://{}", acl.local_addr().unwrap()));
        let key = dir.join("rsacl-ra").join("key");

        withdraw_as(Edition::Dealer, Duration::from_millis(200));
        assert!(acl.accept().is_err(), "the dealer edition called acl");
        assert!(!key.exists(), "the dealer edition wrote a PC key");
        // The same end of support in the employee edition does both.
        withdraw_as(Edition::Employee, Duration::from_millis(200));
        assert!(acl.accept().is_ok());
        assert!(key.exists());

        std::env::remove_var("RSACL_RA_BASE");
        match saved {
            Some(v) => std::env::set_var("LOCALAPPDATA", v),
            None => std::env::remove_var("LOCALAPPDATA"),
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn dealer_card_follows_the_registration() {
        let secs = Duration::from_secs;
        let id = || Some("157690666".to_owned());
        let helper = ["홍길동".to_owned()];
        let mut s = State {
            phase: Phase::Wait,
            number: String::new(),
            until: String::new(),
            target: "DEALER-PC".to_owned(),
            helper: String::new(),
            error: String::new(),
        };
        dealer_step(&mut s, None, &[], secs(19));
        assert_eq!(s.phase, Phase::Wait);
        dealer_step(&mut s, None, &[], secs(20));
        assert_eq!(s.phase, Phase::Error);
        assert!(s.error.contains("인터넷에 연결되어 있는지 확인해 주세요."));
        assert!(s.error.ends_with("DEALER-PC · 서버 응답 없음"));
        // It becomes ready by itself.
        dealer_step(&mut s, id(), &[], secs(0));
        assert_eq!((s.phase.clone(), s.number.as_str()), (Phase::Ready, "157690666"));
        dealer_step(&mut s, id(), &helper, secs(0));
        assert_eq!((s.phase.clone(), s.helper.as_str()), (Phase::Connected, "홍길동"));
        // A session goes on through a lost registration, and a short loss keeps the number on screen.
        dealer_step(&mut s, None, &helper, secs(60));
        assert_eq!(s.phase, Phase::Connected);
        dealer_step(&mut s, None, &[], secs(5));
        assert_eq!((s.phase.clone(), s.number.as_str()), (Phase::Ready, "157690666"));
        let json: serde_json::Value = serde_json::from_str(&s.to_json(Edition::Dealer)).unwrap();
        assert_eq!(json["edition"], "dealer");
        assert_eq!(json["phase"], "ready");
    }
}
