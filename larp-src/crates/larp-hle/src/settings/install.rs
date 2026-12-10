//! The installers of ADVANCED GRAPHICS SETTINGS: ReShade (with add-on
//! support), the Anti Piss Filter preset with its shader packs, and DLSS 5
//! from files the player provides. Each runs `bin\reshade.ps1` (written
//! from the copy built into this program) in a hidden PowerShell, one at a
//! time, its output in `logs\reshade-install.log`. DLSS 5 waits for ReShade.

use std::fs::File;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The script (its own header says what it does).
const SCRIPT: &str = include_str!("reshade.ps1");

pub const RESHADE: &str = "reshade_install";
pub const PRESET: &str = "anti_piss_filter_shader";
pub const DLSS: &str = "dlss5_install";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    ReShade,
    Preset,
    Dlss,
}

impl Kind {
    pub fn of(key: &str) -> Option<Kind> {
        match key {
            RESHADE => Some(Kind::ReShade),
            PRESET => Some(Kind::Preset),
            DLSS => Some(Kind::Dlss),
            _ => None,
        }
    }

    fn arg(self) -> &'static str {
        match self {
            Kind::ReShade => "-ReShadeOnly",
            Kind::Preset => "-AntiPiss",
            Kind::Dlss => "-DlssOnly",
        }
    }

    fn name(self) -> &'static str {
        match self {
            Kind::ReShade => "RESHADE",
            Kind::Preset => "ANTI PISS FILTER SHADER",
            Kind::Dlss => "DLSS 5",
        }
    }
}

struct Job {
    kind: Kind,
    child: Child,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);
/// The last one's result and when it ended.
static DONE: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// What the folder holds, looked at at most once a second: ReShade's DLL, DLSS 5's.
static SEEN: Mutex<Option<(Instant, bool, bool)>> = Mutex::new(None);

/// The folder of `larp.exe`.
fn bin() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(PathBuf::from)
}

fn seen() -> (bool, bool) {
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, reshade, dlss)) = *seen {
        if at.elapsed() < Duration::from_secs(1) {
            return (reshade, dlss);
        }
    }
    let (reshade, dlss) = match bin() {
        // ReShade's DLL is megabytes; a stub of another program is not it.
        Some(bin) => (
            std::fs::metadata(bin.join("dxgi.dll")).is_ok_and(|m| m.len() > 1_000_000),
            bin.join("nvngx_dlssnr.dll").is_file() && std::fs::read_dir(&bin).is_ok_and(|d| d.flatten().any(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("addon64")))),
        ),
        None => (false, false),
    };
    *seen = Some((Instant::now(), reshade, dlss));
    (reshade, dlss)
}

/// ReShade's DLL is in `bin` (as `dxgi.dll`).
pub fn reshade_installed() -> bool {
    seen().0
}

/// DLSS 5's DLL and add-on are in `bin`.
pub fn dlss_installed() -> bool {
    seen().1
}

/// The one running, ended ones noted.
pub fn running() -> Option<Kind> {
    let mut job = JOB.lock().unwrap_or_else(|e| e.into_inner());
    let ended = match job.as_mut() {
        Some(j) => match j.child.try_wait() {
            Ok(None) => return Some(j.kind),
            Ok(Some(status)) => Some(status.code()),
            Err(_) => Some(None),
        },
        None => None,
    };
    let j = job.take()?;
    let text = match (ended.flatten(), j.kind) {
        (Some(0), Kind::Dlss) => "DLSS 5 INSTALLED: RESTART THE GAME".to_owned(),
        (Some(0), Kind::Preset) => "ANTI PISS FILTER SHADER INSTALLED: RESTART THE GAME, THEN PICK THE PRESET IN RESHADE (HOME)".to_owned(),
        (Some(0), Kind::ReShade) => "RESHADE INSTALLED: RESTART THE GAME, HOME OPENS IT".to_owned(),
        (Some(2), Kind::Dlss) => "DLSS 5 NOT INSTALLED: NEEDS NVNGX_DLSSNR.DLL AND THE .ADDON64 IN BIN\\DLSS-5-FILES".to_owned(),
        _ => format!("{} NOT INSTALLED: SEE LOGS\\RESHADE-INSTALL.LOG", j.kind.name()),
    };
    println!("settings       menu: {text}");
    *DONE.lock().unwrap_or_else(|e| e.into_inner()) = Some((text, Instant::now()));
    *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = None;
    None
}

/// The line for the box's foot: that one is running, or has just ended.
pub fn status_note() -> Option<String> {
    if let Some(kind) = running() {
        return Some(format!("INSTALLING {}: DOWNLOADING AND COPYING, THIS TAKES A MOMENT", kind.name()));
    }
    let done = DONE.lock().unwrap_or_else(|e| e.into_inner());
    done.as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(20)).map(|(text, _)| text.clone())
}

/// Enter on an installer's row: starts it. Returns the text for the foot
/// when it does not start.
pub fn press(kind: Kind) -> Option<String> {
    if let Some(now) = running() {
        return Some(format!("{} IS STILL INSTALLING", now.name()));
    }
    if kind == Kind::Dlss && !reshade_installed() {
        return Some("DLSS 5 NEEDS RESHADE: INSTALL RESHADE FIRST".to_owned());
    }
    let Some(bin) = bin() else { return Some("COULD NOT FIND THE BIN FOLDER".to_owned()) };
    let script = bin.join("reshade.ps1");
    if std::fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
        if let Err(e) = std::fs::write(&script, SCRIPT) {
            tracing::warn!("settings: reshade.ps1 not written ({e})");
            return Some("COULD NOT WRITE RESHADE.PS1 IN BIN".to_owned());
        }
    }
    let logs = bin.parent().map(|p| p.join("logs")).filter(|p| p.is_dir()).unwrap_or_else(|| bin.clone());
    let log = File::create(logs.join("reshade-install.log")).ok();
    let mut command = Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-File"])
        .arg(&script)
        .arg(kind.arg())
        .current_dir(&bin)
        .stdin(Stdio::null());
    match log.and_then(|f| f.try_clone().ok().map(|g| (f, g))) {
        Some((out, err)) => command.stdout(out).stderr(err),
        None => command.stdout(Stdio::null()).stderr(Stdio::null()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    match command.spawn() {
        Ok(child) => {
            println!("settings       menu: installing {} ({})", kind.name(), script.display());
            *JOB.lock().unwrap_or_else(|e| e.into_inner()) = Some(Job { kind, child });
            *DONE.lock().unwrap_or_else(|e| e.into_inner()) = None;
            None
        }
        Err(e) => {
            tracing::warn!("settings: PowerShell not started ({e})");
            Some("COULD NOT START POWERSHELL".to_owned())
        }
    }
}
