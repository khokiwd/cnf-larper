//! The layer's settings for the title (`larp_game::settings`): the
//! settings file beside the saves, the values it gives put into the
//! title's settings blocks at the title's own points, and the menu over
//! the game that changes them (F1, [`input`]).
//!
//! How a value reaches the title: at the entry of every
//! `frame_settings_mgr_apply` ([`applying`]), the block the title is about
//! to make current gets every value of ours, so the boot apply has them
//! before anything reads them. What this run puts in is fixed at the start
//! for an option that takes effect at the next start. An option that takes
//! effect while the title runs is changed the way the title's menu pages
//! change a setting: at the entry of the condition of the settings
//! manager's update ([`asking`]), which the title asks every frame, a copy
//! of the current block with the new value goes to the manager's set. The set keeps it as
//! pending, which the update then commits through the apply, or, for a
//! field of the title's restart list, as restart-pending with a frame
//! reset asked for, which the render thread commits at its next frame
//! boundary before it makes the renderer's resources again
//! (`larp_game::settings::When::Reset`).

mod file;
mod install;
mod menu;

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering, AtomicU32};

use larp_game::hooks::SettingsManager;
use larp_game::settings::{BLOCK_SIZE, Kind, SETTINGS, Setting, Startup, Target, When, size, size_of};

pub use menu::{BACK, CONFIRM, DOWN, LEFT, NEXT_PAGE, PAD, PREV_PAGE, RIGHT, TOGGLE, UP, input, window_message};

/// An option's value: one of its choices, or `None`, the title's own (the
/// layer's, for one of the layer's options).
type Pick = Option<usize>;

struct Opt {
    def: &'static Setting,
    /// The file's value.
    wanted: Pick,
    /// What this run puts into the title: the file's value at the start for
    /// an option that takes effect at the next start, the last one given to
    /// the title for one that takes effect at once.
    running: Pick,
    /// A change of an option that takes effect at once, waiting for the
    /// manager's next update.
    queued: Option<Pick>,
    /// The title's own value as its blocks carry it where ours is not in
    /// them (read at its first apply for every option).
    title: Option<f64>,
    /// The environment's value, when a variable fixes the option: its text
    /// and the number.
    env: Option<(String, f64)>,
    /// A number the file gives that is none of the choices, for an option
    /// that takes any ([`any_number`]: the frame-rate cap, 1 to 1000). A
    /// choice made in the menu takes its place.
    custom: Option<f64>,
}

/// Whether option `s` takes any whole number from 1 to 1000 in the file,
/// besides its choices: the frame-rate cap (ported from Darner's
/// frame_rate.rs, whose cap took any rate).
fn any_number(s: &Setting) -> bool {
    s.key == "frame_rate"
}

impl Opt {
    /// The number this run writes, if any.
    fn written(&self) -> Option<f64> {
        self.env
            .as_ref()
            .map(|e| e.1)
            .or_else(|| self.running.map(|i| self.def.choices[i].value))
            .or(self.custom)
    }

    /// When a change takes effect in this run. One of the layer's own
    /// options does not go through the title's settings manager.
    fn when(&self, live: bool) -> When {
        match self.def.when {
            _ if matches!(self.def.target, Target::HudPlacement | Target::HudScale)
                && std::env::var("LARP_EXPERIMENTAL_VIRTUAL_HUD").as_deref() == Ok("1") =>
            {
                if larp_gpu::hud_layout::live() {
                    When::Reset
                } else {
                    When::Start("the experimental HUD frame reset is unavailable")
                }
            }
            When::Now | When::Reset if !live && self.def.target.in_block() => {
                When::Start("no hook of the condition of the settings manager's update")
            }
            When::Reset if matches!(self.def.target, Target::Upscaler | Target::UpscalerScale) && !larp_gpu::dlss::live() => {
                When::Start("neither DLSS nor FSR is there, or no hook of the title's frame reset")
            }
            w => w,
        }
    }

    fn text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            None if let Some(v) = self.custom => self.number(v),
            None if let Some(ours) = self.def.target.layer_default() => format!("default ({ours})"),
            None => match self.title {
                Some(v) => format!("title ({})", self.number(v)),
                None => "title".to_owned(),
            },
        }
    }

    /// Display text for the F10 overlay menu (localised, unlike [`Self::text`]).
    fn display_text(&self, pick: Pick) -> String {
        match pick {
            Some(i) => self.def.choices[i].text.to_owned(),
            None if let Some(ours) = self.def.target.layer_default() => {
                let default_word = larp_core::i18n::text("menu.value.default");
                let ours_label = match self.def.target {
                    Target::Upscaler | Target::FrameGenerator => {
                        larp_core::i18n::text("menu.default.dlss_or_fsr").to_owned()
                    }
                    _ => ours.to_owned(),
                };
                format!("{default_word} ({ours_label})")
            }
            None => {
                let title_word = larp_core::i18n::text("menu.value.title");
                match self.title {
                    Some(v) => format!("{title_word} ({})", self.number(v)),
                    None => title_word.to_owned(),
                }
            }
        }
    }

    /// A number as its choice's text if one has it.
    fn number(&self, v: f64) -> String {
        if let Some(c) = self.def.choices.iter().find(|c| (c.value - v).abs() < 1e-4) {
            return c.text.to_owned();
        }
        if let Target::OutputSize { .. } = self.def.target {
            let (w, h) = size_of(v);
            return format!("{w}x{h}");
        }
        let t = format!("{v:.3}");
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

struct State {
    path: PathBuf,
    file: file::File,
    opts: Vec<Opt>,
    menu: menu::Menu,
    /// The title's settings manager as the hooks found it, and whether its
    /// update is hooked (changes at once).
    manager: Option<&'static SettingsManager>,
    live: bool,
    /// The title's first apply was seen.
    applied: bool,
    /// The detail distance the zoom lowers.
    lod: LodZoom,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// A change waits for the manager's update: the one thing the update's
/// hook reads while none does.
static QUEUED: AtomicBool = AtomicBool::new(false);
/// Whether the F10 settings menu overlay is currently open (lock-free read).
static MENU_OPEN: AtomicBool = AtomicBool::new(false);

pub(super) fn menu_open() -> bool {
    MENU_OPEN.load(Ordering::Relaxed)
}

pub(super) fn set_menu_open(open: bool) {
    MENU_OPEN.store(open, Ordering::Relaxed);
}

fn state() -> std::sync::MutexGuard<'static, Option<State>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The COLOR LUT option with a choice for each table found beside the
/// program; any other option as it is.
fn with_luts(def: &'static Setting) -> &'static Setting {
    if def.target != Target::Lut {
        return def;
    }
    static WITH: std::sync::OnceLock<Setting> = std::sync::OnceLock::new();
    WITH.get_or_init(|| {
        let mut choices = def.choices.to_vec();
        choices.extend(
            larp_gpu::lut::names()
                .iter()
                .enumerate()
                .map(|(i, &text)| larp_game::settings::Choice { text, value: (i + 1) as f64 }),
        );
        Setting { choices: choices.leak(), ..*def }
    })
}

/// The choice of `s` whose text is `value` (any case) or whose number it
/// is; `Some(None)` for `default`, `None` if it is neither.
fn parse(s: &Setting, value: &str) -> Option<Pick> {
    if value.eq_ignore_ascii_case("default") {
        return Some(None);
    }
    if let Some(i) = s
        .choices
        .iter()
        .position(|c| c.text.eq_ignore_ascii_case(value))
    {
        return Some(Some(i));
    }
    let n = value.parse::<f64>().ok()?;
    s.choices
        .iter()
        .position(|c| (c.value - n).abs() < 1e-4)
        .map(Some)
}

/// The environment's value for `s`, if a variable fixes it.
fn env(s: &Setting) -> Option<(String, f64)> {
    let var = s.env?;
    let text = if matches!(s.target, Target::OutputSize { .. }) {
        ["LARP_NATIVE_OUTPUT", "LARP_NATIVE_SIZE", var]
            .into_iter()
            .find_map(|name| std::env::var(name).ok())?
    } else {
        std::env::var(var).ok()?
    };
    let value = match s.target {
        Target::UpscalerScale => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| (0.33..=1.0).contains(v)),
        Target::Field { .. } => {
            if s.env == Some("LARP_FRAME_RATE") {
                parse_frame_rate_value(&text)
            } else {
                text.trim()
                    .parse::<u32>()
                    .ok()
                    .filter(|r| (1..=1000).contains(r))
                    .map(f64::from)
            }
        }
        // One of the option's own values, by its text, or its number; off
        // also leaves the title's upscaler unhooked
        // (`larp_gpu::dlss::wanted`).
        Target::Upscaler | Target::FrameGenerator => match text.trim() {
            "0" if s.target == Target::Upscaler => Some(0.0),
            "1" => Some(1.0),
            "2" => Some(2.0),
            "3" => Some(3.0),
            "4" => Some(4.0),
            "5" if s.target == Target::FrameGenerator => Some(5.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // A strength from 0 to 1, or off.
        Target::Sharpening => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (0.0..=1.0).contains(v)),
        },
        Target::Exposure => match text.trim() {
            t if t.eq_ignore_ascii_case("off") => Some(0.0),
            t => t.parse::<f64>().ok().filter(|v| (-2.0..=2.0).contains(v)),
        },
        // One of the option's own values, by its text.
        // A percent: its text, or the number (`110`, `110%`, `100% (native)`).
        Target::FieldOfView => {
            let t = text.trim();
            s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value).or_else(|| {
                let n = t.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("").parse::<f64>().ok()?;
                s.choices.iter().find(|c| c.value == n).map(|c| c.value)
            })
        }
        Target::HudPlacement | Target::HudScale | Target::Reflex => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The same, or the variable's numbers: 0 none, 1 or 2 one picture
        // to each frame, 3 two, 4 three.
        Target::FrameGeneration => match text.trim() {
            "0" => Some(0.0),
            "1" | "2" => Some(1.0),
            "3" => Some(2.0),
            "4" => Some(3.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // One of the title's sizes, by its text (`2560x1440`).
        Target::OutputSize { .. } => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(text.trim())).map(|c| c.value),
        // The variable of an effect left out (`LARP_NO_VIGNETTE=1`) turns the
        // effect off; HDR's (`LARP_HDR=1`) turns it on.
        Target::Startup(which) => {
            let set = match text.trim().to_ascii_lowercase().as_str() {
                "1" | "on" | "true" => Some(true),
                "0" | "off" | "false" | "" => Some(false),
                _ => None,
            };
            if which == Startup::Aspect {
                let v = ["16:9", "16:10", "21:9", "32:9", "4:3", "auto"].iter().position(|n| n.eq_ignore_ascii_case(text.trim()));
                return match v {
                    Some(i) => Some((text.trim().to_owned(), i as f64)),
                    None => {
                        tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
                        None
                    }
                };
            }
            if which == Startup::Prompts {
                return match text.trim().to_ascii_lowercase().as_str() {
                    "0" | "xbox" => Some((text.trim().to_owned(), 0.0)),
                    "1" | "playstation" | "ps5" | "ps" => Some((text.trim().to_owned(), 1.0)),
                    "2" | "keyboard" | "keys" => Some((text.trim().to_owned(), 2.0)),
                    _ => {
                        tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
                        None
                    }
                };
            }
            if which == Startup::MouseSens {
                return match text.trim().trim_end_matches(['x', 'X']).parse::<f64>() {
                    Ok(v) if (0.05..=10.0).contains(&v) => Some((text.trim().to_owned(), v)),
                    _ => {
                        tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
                        None
                    }
                };
            }
            if which == Startup::Fullscreen {
                return match text.trim().to_ascii_lowercase().as_str() {
                    "0" | "off" | "false" | "" => Some((text.trim().to_owned(), 0.0)),
                    "1" | "on" | "true" | "bars" => Some((text.trim().to_owned(), 1.0)),
                    "2" | "stretch" | "stretched" => Some((text.trim().to_owned(), 2.0)),
                    _ => {
                        tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
                        None
                    }
                };
            }
            set.map(|set| f64::from(u8::from(set != which.is_effect())))
        }
        // The levels down, 0 to 2, or one of the option's own values.
        Target::TextureDetail | Target::FirstPerson | Target::KiroshiZoom | Target::KiroshiZoomDetail | Target::FullAds | Target::MouseSmoothing => match text.trim() {
            "0" => Some(0.0),
            "1" => Some(1.0),
            "2" if matches!(s.target, Target::TextureDetail | Target::MouseSmoothing) => Some(2.0),
            t => s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(t)).map(|c| c.value),
        },
        // A table's name.
        Target::Lut => with_luts(SETTINGS.iter().find(|d| d.target == Target::Lut)?)
            .choices
            .iter()
            .find(|c| c.text.eq_ignore_ascii_case(text.trim()))
            .map(|c| c.value),
        Target::NvapiCvv => match text.trim().to_ascii_lowercase().as_str() {
            "0" | "off" | "false" | "no" => Some(0.0),
            "1" | "on" | "true" | "yes" => Some(1.0),
            _ => None,
        },
        Target::Language => {
            let trimmed = text.trim();
            if trimmed.eq_ignore_ascii_case("auto") || trimmed.eq_ignore_ascii_case("system") {
                Some(-1.0)
            } else {
                larp_core::i18n::language_tag(trimmed)
                    .and_then(|tag| s.choices.iter().find(|c| c.text.eq_ignore_ascii_case(tag)))
                    .map(|c| c.value)
            }
        }
    };
    match value {
        Some(v) => Some((text.trim().to_owned(), v)),
        None => {
            tracing::warn!("settings: {var}={text} is not a value this option takes, not used");
            None
        }
    }
}

/// Gives the layer the value of one of its own options that takes effect
/// while the title runs (`None`: its default); nothing for the others.
fn ours(target: Target, value: Option<f64>) {
    use larp_gpu::reflex::{self, Mode};
    match target {
        Target::Reflex => reflex::set(match value {
            Some(0.0) => Mode::Off,
            Some(1.0) => Mode::On,
            Some(2.0) => Mode::Boost,
            _ => Mode::Auto,
        }),
        Target::FrameGeneration => {
            larp_gpu::dlssfg::ask(value.unwrap_or(0.0) as u32);
        }
        Target::Upscaler => larp_gpu::dlss::ask_upscaler(value.map(|v| v as u32)),
        Target::UpscalerScale => larp_gpu::dlss::ask_scale(value.unwrap_or(0.5)),
        Target::Sharpening => larp_gpu::sharpen::ask(value.unwrap_or(0.0)),
        Target::Lut => larp_gpu::lut::ask(value.unwrap_or(0.0) as usize),
        Target::Exposure => larp_gpu::planes::ask_exposure(value.unwrap_or(0.0)),
        Target::HudPlacement => larp_gpu::hud_layout::ask_placement(value.unwrap_or(0.0)),
        Target::HudScale => larp_gpu::hud_layout::ask_scale(value.unwrap_or(1.0)),
        Target::FrameGenerator => larp_gpu::dlssfg::ask_generator(value.map(|v| v as u32)),
        Target::TextureDetail => larp_gpu::cardmem::ask_texture_drop(value.unwrap_or(0.0) as u32),
        Target::NvapiCvv => larp_gpu::nvapi::ask(value.is_some_and(|v| v >= 0.5)),
        Target::FirstPerson => crate::firstperson::set(value == Some(1.0)),
        Target::KiroshiZoom => crate::zoom::set(value == Some(1.0)),
        Target::KiroshiZoomDetail => crate::zoom::set_detail(value == Some(1.0)),
        Target::MouseSmoothing => crate::mouselook::set_smoothing(value.unwrap_or(0.0) as u32),
        Target::FullAds => crate::firstperson::set_ads(value == Some(1.0)),
        Target::FieldOfView => crate::firstperson::set_fov(value.unwrap_or(100.0) as u32),
        Target::Language => {
            const LANG_TAGS: [&str; 9] =
                ["en", "de", "fr", "pl", "tr", "zh-CN", "zh-TW", "es", "pt-BR"];
            let tag = match value {
                Some(v) if v >= 0.0 => LANG_TAGS.get(v as usize).copied(),
                _ => None,
            };
            larp_core::i18n::set_language(tag);
        }
        // Read once, before the title runs; a change of the file waits for
        // the next start.
        Target::Startup(which) => startup(which, value),
        Target::Field { .. } | Target::OutputSize { .. } => {}
    }
}

/// A switch read once ([`Startup`]) given its value (`None`: its default,
/// the effect shown and HDR off).
fn startup(which: Startup, value: Option<f64>) {
    use larp_gpu::strips::{self, Effect};
    let on = value.is_none_or(|v| v != 0.0);
    // 2: in photo mode only, so left out as for off, and kept while it is open.
    let photo = value == Some(2.0);
    let effect = |e: Effect| {
        strips::ask(e, !on || photo);
        strips::ask_photo_only(e, photo);
    };
    match which {
        Startup::Vignette => effect(Effect::Vignette),
        Startup::DarkEdges => effect(Effect::ScreenGradient),
        Startup::DepthOfField => effect(Effect::DepthOfField),
        Startup::HeatHaze => effect(Effect::HeatHaze),
        Startup::ScreenOverlay => effect(Effect::ScreenOverlay),
        Startup::HazeScatter => effect(Effect::HazeScatter),
        Startup::Bloom => effect(Effect::Bloom),
        Startup::ChromaticAberration => effect(Effect::ChromaticAberration),
        Startup::AimVignette | Startup::LensFlare => {
            let i = patch_index(which);
            PATCH_OFF[i].store(!on, Ordering::Relaxed);
            PATCH_PHOTO[i].store(photo, Ordering::Relaxed);
            set_patch(i);
        }
        Startup::Hdr => larp_gpu::hdr::ask(on),
        Startup::Preload => PRELOAD.store(on, Ordering::Relaxed),
        Startup::Aspect => ASPECT.store(value.map_or(255, |v| v as u8), Ordering::Relaxed),
        Startup::Prompts => crate::modules::gameinput::mnk::set_prompts(value.map_or(255, |v| v as u8)),
        Startup::Fullscreen => larp_gpu::fullscreen::ask(value.unwrap_or(0.0) as u32),
        Startup::RayReconstruction => larp_gpu::dlss::ask_ray_reconstruction(value.is_some_and(|v| v != 0.0)),
        Startup::MouseSens => crate::mouselook::set_scale(value.unwrap_or(1.0) as f32),
        Startup::RawMouse => crate::mouselook::set_raw(value.is_none_or(|v| v != 0.0)),
    }
}

/// Whether the pipelines of earlier runs are to be made before the title
/// (`apps/larp` `preload.rs`). Known from [`load`] on.
static PRELOAD: AtomicBool = AtomicBool::new(false);

/// The preload option's value.
pub fn preload_wanted() -> bool {
    PRELOAD.load(Ordering::Relaxed)
}

/// The aspect ratio option's value (an index of its choices; 255: none).
static ASPECT: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(255);

/// The aspect ratio asked for (`16:9`, `16:10`, `21:9`, `32:9`, `4:3` or
/// `auto`), if one is. Known from [`load`] on.
pub fn aspect() -> Option<&'static str> {
    ["16:9", "16:10", "21:9", "32:9", "4:3", "auto"].get(usize::from(ASPECT.load(Ordering::Relaxed))).copied()
}

/// The patches of the title's code (`apps/larp` `effects.rs`) the settings
/// ask for: left out when set.
static PATCHES: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
static PATCH_STATUS: Mutex<[String; 2]> = Mutex::new([const { String::new() }; 2]);

/// Each patched effect's switch: off, or in photo mode alone.
static PATCH_OFF: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
static PATCH_PHOTO: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
static PHOTO_OPEN: AtomicBool = AtomicBool::new(false);

/// The byte the patch of effect `i` reads, from its switch and photo mode.
fn set_patch(i: usize) {
    let photo = PATCH_PHOTO[i].load(Ordering::Relaxed);
    let left_out = if photo { !PHOTO_OPEN.load(Ordering::Relaxed) } else { PATCH_OFF[i].load(Ordering::Relaxed) };
    PATCHES[i].store(left_out, Ordering::Relaxed);
}

/// Photo mode was opened or closed.
pub fn set_photo_open(open: bool) {
    PHOTO_OPEN.store(open, Ordering::Relaxed);
    larp_gpu::strips::set_photo_open(open);
    set_patch(0);
    set_patch(1);
}

fn patch_index(which: Startup) -> usize {
    usize::from(which == Startup::LensFlare)
}

/// Whether the effect `which` ([`Startup::AimVignette`] or
/// [`Startup::LensFlare`]) is to be left out by a patch of the title's
/// code. Known from [`load`] on.
pub fn patch_wanted(which: Startup) -> bool {
    PATCHES[patch_index(which)].load(Ordering::Relaxed)
}

/// The address of the byte that is not 0 while the effect `which` is to be
/// left out, for the patch's code to read as it runs.
pub fn patch_flag(which: Startup) -> usize {
    PATCHES[patch_index(which)].as_ptr() as usize
}

/// What became of the patch `which`, for the menu.
pub fn patch_report(which: Startup, line: impl Into<String>) {
    PATCH_STATUS.lock().unwrap_or_else(|e| e.into_inner())[patch_index(which)] = line.into();
}

/// How one of the layer's own options stands, where it can say: a line
/// for the menu, empty with nothing to say.
fn ours_status(target: Target) -> String {
    match target {
        Target::NvapiCvv => larp_gpu::nvapi::status(),
        Target::FirstPerson | Target::KiroshiZoom | Target::KiroshiZoomDetail | Target::FullAds | Target::MouseSmoothing | Target::Language => String::new(),
        Target::Reflex => larp_gpu::reflex::status(),
        Target::FrameGeneration => larp_gpu::dlssfg::status(),
        Target::Upscaler | Target::UpscalerScale => larp_gpu::dlss::status(),
        Target::Sharpening => larp_gpu::sharpen::status(),
        Target::Lut => larp_gpu::lut::status(),
        Target::Exposure => larp_gpu::planes::exposure_status(),
        Target::HudPlacement | Target::HudScale | Target::FieldOfView => String::new(),
        Target::FrameGenerator => larp_gpu::dlssfg::status(),
        Target::TextureDetail => larp_gpu::cardmem::texture_drop_status(),
        Target::Startup(which) => {
            use larp_gpu::strips::{self, Effect};
            match which {
                Startup::Vignette => strips::status(Effect::Vignette),
                Startup::DarkEdges => strips::status(Effect::ScreenGradient),
                Startup::DepthOfField => strips::status(Effect::DepthOfField),
                Startup::HeatHaze => strips::status(Effect::HeatHaze),
                Startup::ScreenOverlay => strips::status(Effect::ScreenOverlay),
                Startup::HazeScatter => strips::status(Effect::HazeScatter),
                Startup::Bloom => strips::status(Effect::Bloom),
                Startup::ChromaticAberration => strips::status(Effect::ChromaticAberration),
                Startup::AimVignette | Startup::LensFlare => {
                    PATCH_STATUS.lock().unwrap_or_else(|e| e.into_inner())[patch_index(which)].clone()
                }
                Startup::Hdr => larp_gpu::hdr::status(),
                Startup::RayReconstruction => larp_gpu::dlss::ray_reconstruction_status(),
                Startup::Preload | Startup::Fullscreen | Startup::Prompts | Startup::Aspect | Startup::MouseSens | Startup::RawMouse => String::new(),
            }
        }
        Target::Field { .. } | Target::OutputSize { .. } => String::new(),
    }
}

static CONSOLE_FROM_COMMAND_LINE: AtomicBool = AtomicBool::new(false);

/// Whether the command line chose the console (the menu's choice is then
/// not used).
pub fn console_from_command_line(given: bool) {
    CONSOLE_FROM_COMMAND_LINE.store(given, Ordering::Relaxed);
}

/// Writes the file's text, through a new file put in its place.
fn save(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let new = path.with_extension("ini.new");
    std::fs::write(&new, text)?;
    std::fs::rename(&new, path)
}

/// Reads the settings file at `path`, writing it with its defaults first
/// if there is none, and says in the log what it changes. Call before the
/// title runs.
/// Returns the explicitly requested output resolution `(width, height)` from
/// `LARP_RESOLUTION` or `settings.ini`, or `None` when left at default.
pub fn requested_resolution() -> Option<(u32, u32)> {
    let guard = state();
    let s = guard.as_ref()?;
    for o in &s.opts {
        if matches!(o.def.target, Target::OutputSize { .. }) {
            let val = o
                .env
                .as_ref()
                .map(|(_, v)| *v)
                .or_else(|| o.running.map(|i| o.def.choices[i].value));
            if let Some(v) = val {
                return Some(size_of(v));
            }
        }
    }
    None
}

pub fn load(path: PathBuf) {
    crate::modules::gameinput::mnk::set_settings_file(&path);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            let text = file::default_text();
            match save(&path, &text) {
                Ok(()) => println!(
                    "settings       {} written with its defaults",
                    path.display()
                ),
                Err(e) => tracing::warn!(
                    "settings: {} not written ({e}), the defaults are used",
                    path.display()
                ),
            }
            text
        }
        Err(e) => {
            tracing::warn!(
                "settings: {} not read ({e}), the defaults are used",
                path.display()
            );
            String::new()
        }
    };
    let file = file::File::parse(&text);
    let mut opts: Vec<Opt> = SETTINGS
        .iter()
        .map(|def| with_luts(def))
        .map(|def| Opt {
            def,
            wanted: None,
            running: None,
            queued: None,
            title: None,
            custom: None,
            env: env(def),
        })
        .collect();
    for line in file.strays() {
        tracing::warn!(
            "settings: {} line {line}: not a `key = value` line, ignored",
            path.display()
        );
    }
    for e in file.entries() {
        let Some(o) = opts.iter_mut().find(|o| o.def.key == e.key) else {
            tracing::warn!(
                "settings: {} line {}: unknown key `{}`, ignored",
                path.display(),
                e.line,
                e.key
            );
            continue;
        };
        if o.def.at_launch() {
            // Not read from the file; `default` there asks for nothing.
            if !e.value.eq_ignore_ascii_case("default") {
                tracing::warn!(
                    "settings: {} line {}: {} is given at the launch ({}), not in this file; ignored",
                    path.display(),
                    e.line,
                    e.key,
                    o.def.env.unwrap_or_default()
                );
            }
            continue;
        }
        let number = || e.value.parse::<u32>().ok().filter(|n| any_number(o.def) && (1..=1000).contains(n));
        match parse(o.def, e.value) {
            Some(pick) => {
                o.wanted = pick;
                o.custom = None;
            }
            None if number().is_some() => {
                o.wanted = None;
                o.custom = number().map(f64::from);
            }
            None => tracing::warn!(
                "settings: {} line {}: `{}` is not a value of {} ({}), ignored",
                path.display(),
                e.line,
                e.value,
                e.key,
                file::values(o.def)
            ),
        }
    }
    for o in &mut opts {
        o.running = o.wanted;
        if o.def.target != Target::Language || o.written().is_some() {
            ours(o.def.target, o.written());
        }
    }
    let set: Vec<String> = opts
        .iter()
        .filter(|o| o.wanted.is_some() || o.custom.is_some())
        .map(|o| format!("{}={}", o.def.key, o.text(o.wanted)))
        .collect();
    let fixed: Vec<String> = opts
        .iter()
        .filter_map(|o| {
            o.env
                .as_ref()
                .map(|(t, _)| format!("{}={t} ({})", o.def.key, o.def.env.unwrap_or_default()))
        })
        .collect();
    println!(
        "settings       {}: {}{}",
        path.display(),
        if set.is_empty() {
            "every option at default (the title's own values)".to_owned()
        } else {
            format!(
                "{} of {} options set: {}",
                set.len(),
                opts.len(),
                set.join(", ")
            )
        },
        if fixed.is_empty() {
            String::new()
        } else {
            format!("; fixed by the environment: {}", fixed.join(", "))
        }
    );
    for o in opts.iter().filter(|o| matches!(o.def.target, Target::OutputSize { .. })) {
        if let Some(value) = o.written() {
            let (width, height) = size_of(value);
            larp_gpu::set_present_size(width, height);
        }
        let given = match (&o.env, o.running) {
            (Some((_, v)), _) => format!("{} from {}", o.number(*v), o.def.env.unwrap_or_default()),
            (None, Some(i)) => format!("{} from {}", o.def.choices[i].text, path.display()),
            (None, None) => "the title's own, its saved setting".to_owned(),
        };
        println!("resolution     the title's output size this run: {given}");
    }
    *state() = Some(State {
        path,
        file,
        opts,
        menu: menu::Menu::default(),
        manager: None,
        live: false,
        applied: false,
        lod: LodZoom::default(),
    });
}

/// The output size this run asks for (the environment's); `None` where the
/// title keeps its own saved one. Known from [`load`] on.
pub fn output_size() -> Option<(u32, u32)> {
    let guard = state();
    let s = guard.as_ref()?;
    let o = s.opts.iter().find(|o| matches!(o.def.target, Target::OutputSize { .. }))?;
    o.env.as_ref().map(|(_, v)| size_of(*v))
}

/// The title's settings manager is hooked: its apply always, its update's
/// condition if `live` (else every change waits for the next start).
pub fn hooked(manager: &'static SettingsManager, live: bool) {
    if let Some(s) = state().as_mut() {
        s.manager = Some(manager);
        s.live = live;
    }
    #[cfg(feature = "diagnostics")]
    if live {
        let _ = count::TABLE.set(manager);
        larp_gpu::on_report(count::report);
    }
}

/// Diagnostics: what the hooks of the manager's update and of its condition
/// saw since the last report, so a run's log says whether a change made in
/// the menu was given, held by a flag of the manager ([`asking`] gives
/// nothing while either is set), and committed by an update.
#[cfg(feature = "diagnostics")]
mod count {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    use larp_game::hooks::SettingsManager;

    /// The manager's offsets, read at every entry without the state's lock.
    pub(super) static TABLE: OnceLock<&'static SettingsManager> = OnceLock::new();
    /// Updates entered, and times the update's condition was asked.
    static CALLS: AtomicU64 = AtomicU64::new(0);
    static ASKED: AtomicU64 = AtomicU64::new(0);
    /// Of them, with the pending flag set and with the restart flag set at
    /// entry, whether or not a change of ours waited.
    static PENDING: AtomicU64 = AtomicU64::new(0);
    static RESTART: AtomicU64 = AtomicU64::new(0);
    /// Of them, with a change of ours waiting, and of those held by a flag.
    static WAITING: AtomicU64 = AtomicU64::new(0);
    static HELD: AtomicU64 = AtomicU64::new(0);
    /// Sets of ours given, and of those the title took as no change.
    static GIVEN: AtomicU64 = AtomicU64::new(0);
    static UNCHANGED: AtomicU64 = AtomicU64::new(0);

    /// At the update's entry.
    ///
    /// # Safety
    /// As [`super::updating`].
    pub(super) unsafe fn entered(manager: usize) {
        CALLS.fetch_add(1, Relaxed);
        let Some(m) = TABLE.get() else { return };
        // SAFETY: the manager's flag bytes (the caller; offsets of the table).
        let (pending, restart) = unsafe {
            (
                ((manager + m.pending_flag_at) as *const u8).read() != 0,
                ((manager + m.restart_flag_at) as *const u8).read() != 0,
            )
        };
        PENDING.fetch_add(u64::from(pending), Relaxed);
        RESTART.fetch_add(u64::from(restart), Relaxed);
    }

    pub(super) fn asked() {
        ASKED.fetch_add(1, Relaxed);
    }

    pub(super) fn waiting() {
        WAITING.fetch_add(1, Relaxed);
    }

    pub(super) fn held() {
        HELD.fetch_add(1, Relaxed);
    }

    pub(super) fn given(changed: bool) {
        GIVEN.fetch_add(1, Relaxed);
        UNCHANGED.fetch_add(u64::from(!changed), Relaxed);
    }

    /// The report's line: when the update ran or a change of ours waits.
    pub(super) fn report() {
        let take = |c: &AtomicU64| c.swap(0, Relaxed);
        let (calls, asked) = (take(&CALLS), take(&ASKED));
        let (pending, restart) = (take(&PENDING), take(&RESTART));
        let (waiting, held) = (take(&WAITING), take(&HELD));
        let (given, unchanged) = (take(&GIVEN), take(&UNCHANGED));
        let queued = super::QUEUED.load(Relaxed);
        if calls == 0 && given == 0 && !queued {
            return;
        }
        tracing::debug!(
            "settings manager's update since the last report: {calls} calls, at entry the pending flag set in \
             {pending} and the restart flag in {restart}; its condition asked {asked} times, {waiting} with a \
             change of ours waiting, {held} of them held by a flag; {given} sets given ({unchanged} taken as no \
             change); a change of ours waiting now: {}",
            if queued { "yes" } else { "no" }
        );
    }
}

/// Reads a field of a settings block.
///
/// # Safety
/// `block` must be a settings block of [`BLOCK_SIZE`] bytes.
unsafe fn read(block: *const u8, at: usize, kind: Kind) -> f64 {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => f64::from(p.read()),
            Kind::U32 => f64::from(p.cast::<u32>().read_unaligned()),
            Kind::I32 => f64::from(p.cast::<i32>().read_unaligned()),
            Kind::F32 => f64::from(p.cast::<f32>().read_unaligned()),
        }
    }
}

/// Writes a field of a settings block.
///
/// # Safety
/// As [`read`], and the block writable.
unsafe fn write(block: *mut u8, at: usize, kind: Kind, v: f64) {
    // SAFETY: inside the block, by the caller and the table.
    unsafe {
        let p = block.add(at);
        match kind {
            Kind::Bool => p.write(u8::from(v != 0.0)),
            Kind::U32 => p.cast::<u32>().write_unaligned(v as u32),
            Kind::I32 => p.cast::<i32>().write_unaligned(v as i32),
            Kind::F32 => p.cast::<f32>().write_unaligned(v as f32),
        }
    }
}

/// The value an option has in a settings block; `None` for one of the
/// layer's own options.
///
/// # Safety
/// As [`read`].
unsafe fn get(block: *const u8, target: Target) -> Option<f64> {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => Some(read(block, at, kind)),
            Target::OutputSize { width_at, height_at } => Some(size(
                read(block, width_at, Kind::U32) as u32,
                read(block, height_at, Kind::U32) as u32,
            )),
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::Lut
            | Target::HudPlacement
            | Target::HudScale
            | Target::FieldOfView
            | Target::Exposure
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::NvapiCvv
            | Target::FirstPerson
            | Target::KiroshiZoom
            | Target::KiroshiZoomDetail
            | Target::MouseSmoothing
            | Target::FullAds
            | Target::Language
            | Target::Startup(_) => None,
        }
    }
}

/// Puts an option's value into a settings block; nothing for one of the
/// layer's own options.
///
/// # Safety
/// As [`write`].
unsafe fn put(block: *mut u8, target: Target, v: f64) {
    // SAFETY: the caller's block; the offsets lie inside it (the table).
    unsafe {
        match target {
            Target::Field { at, kind } => write(block, at, kind, v),
            Target::OutputSize { width_at, height_at } => {
                let (w, h) = size_of(v);
                write(block, width_at, Kind::U32, f64::from(w));
                write(block, height_at, Kind::U32, f64::from(h));
                // When rendering below 4K (e.g. 2560x1440 or 1920x1080 on Series X), enable
                // the title's legacy 4K UI layout flag (+0x638) and size (+0x63C/+0x640) so
                // HUD/menus scale properly and match the patched UI memory pool (Issues #7, #14).
                if (w, h) != (3840, 2160) {
                    write(block, 0x638, Kind::Bool, 1.0);
                    let legacy = if std::env::var("LARP_EXPERIMENTAL_VIRTUAL_HUD").as_deref() == Ok("1") {
                        larp_gpu::hud_layout::active_virtual_size()
                            .or_else(|| larp_gpu::hud_layout::selected_virtual_size((w, h)))
                            .unwrap_or((3840, 2160))
                    } else {
                        (3840, 2160)
                    };
                    write(block, 0x63C, Kind::U32, f64::from(legacy.0));
                    write(block, 0x640, Kind::U32, f64::from(legacy.1));
                }
            }
            Target::UpscalerScale
            | Target::Reflex
            | Target::Upscaler
            | Target::Sharpening
            | Target::Lut
            | Target::HudPlacement
            | Target::HudScale
            | Target::FieldOfView
            | Target::Exposure
            | Target::FrameGeneration
            | Target::FrameGenerator
            | Target::TextureDetail
            | Target::NvapiCvv
            | Target::FirstPerson
            | Target::KiroshiZoom
            | Target::KiroshiZoomDetail
            | Target::MouseSmoothing
            | Target::FullAds
            | Target::Language
            | Target::Startup(_) => {}
        }
    }
}

/// At the entry of `frame_settings_mgr_apply(manager, block, flag)`: our
/// values into `block`, which the title is about to make current; the
/// title's own values read from it first where ours are not in it.
///
/// # Safety
/// `block` must be the title's settings block, [`BLOCK_SIZE`] bytes,
/// writable, and not read by another thread meanwhile.
pub unsafe fn applying(block: *mut u8) {
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let first = !s.applied;
    s.applied = true;
    // A block that carries the zoom's lowered detail distance (a copy of the
    // current one) gets the unzoomed value back before anything reads it.
    let lod = lod_target();
    if let Some(Target::Field { at, kind }) = lod {
        // SAFETY: the caller's block; the offset lies inside it (the table).
        unsafe {
            if let Some(base) = s.lod.unzoomed(read(block, at, kind)) {
                write(block, at, kind, base);
            }
        }
    }
    let mut ours = Vec::new();
    for o in &mut s.opts {
        // SAFETY: the caller's block.
        let Some(was) = (unsafe { get(block, o.def.target) }) else {
            continue;
        };
        let mut written = o.written();
        if written.is_none() {
            if o.def.key == "shadow_soft_shadows" && was > 0.0 {
                written = Some(0.0);
            } else if o.def.key == "taa" && bypass_game_taa() && larp_gpu::dlss::external_active() {
                written = Some(0.0);
            }
        }
        if o.def.env == Some("LARP_FRAME_RATE") {
            larp_gpu::reflex::set_frame_cap(written.unwrap_or(was));
        }
        match written {
            None => o.title = Some(was),
            Some(v) => {
                if first {
                    o.title = Some(was);
                }
                // SAFETY: as above, and writable (the caller).
                unsafe { put(block, o.def.target, v) };
                if first {
                    ours.push(format!(
                        "{} {} (the title's {})",
                        o.def.key,
                        o.number(v),
                        o.number(was)
                    ));
                }
                if o.def.env == Some("LARP_FRAME_RATE") && o.env.is_some() && was != v {
                    println!(
                        "frame rate     the title's settings held a cap of {was} frames a second: made {v} (LARP_FRAME_RATE)"
                    );
                }
            }
        }
    }
    // The zoom's lowered detail distance, over what the block now holds.
    if let Some(Target::Field { at, kind }) = lod {
        let factor = crate::zoom::detail();
        // SAFETY: the caller's block, writable.
        unsafe {
            let out = s.lod.zoomed(read(block, at, kind), factor);
            write(block, at, kind, out);
        }
        LOD_GIVEN.store(factor.to_bits(), Ordering::Release);
    }
    // SAFETY: the caller supplies the complete writable settings block.
    unsafe { apply_motion_blur_floor(block) };
    // The layer's frame clock follows the cap the title makes current
    // (`larp_gpu::frame::ask_rate`): ours, or the title's own.
    if let Some(Target::Field { at, kind }) = SETTINGS.iter().find(|d| d.key == "frame_rate").map(|d| d.target) {
        // SAFETY: the caller's block; the offset lies inside it (the table).
        let rate = unsafe { read(block, at, kind) };
        larp_gpu::frame::ask_rate(rate as u32);
        // The title takes caps up to its display's 60: a faster cap (or
        // none) is given to it as 60, and the layer's own clock keeps the
        // rate asked ([`larp_gpu::frame::ask_rate`] above). Written after
        // the title's value was read, so the next apply starts from ours.
        if rate > 60.0 {
            // SAFETY: the caller's block, writable.
            unsafe { put(block, Target::Field { at, kind }, 60.0) };
        }
        // The title's target frame rate is the display's refresh over its
        // "sync interval" (2 on a 60 Hz display: 30), whatever the cap says,
        // unless the player set one: a cap above 30 asks for every refresh.
        let free = s.opts.iter().find(|o| o.def.key == "sync_interval").is_some_and(|o| o.written().is_none());
        if free && rate > 30.0 {
            if let Some(d) = SETTINGS.iter().find(|d| d.key == "sync_interval") {
                // SAFETY: the caller's block, writable.
                unsafe { put(block, d.target, 1.0) };
            }
        }
    }
    if first {
        println!(
            "settings       the title's first settings apply: {}",
            if ours.is_empty() {
                "nothing of ours in it".to_owned()
            } else {
                format!("ours put in: {}", ours.join(", "))
            }
        );
    }
}

/// The zoom factor in the detail distance the title last got from us (`f32` bits).
static LOD_GIVEN: AtomicU32 = AtomicU32::new(0x3F80_0000);

fn lod_target() -> Option<Target> {
    static TARGET: std::sync::OnceLock<Option<Target>> = std::sync::OnceLock::new();
    *TARGET.get_or_init(|| SETTINGS.iter().find(|d| d.key == "lod_scale").map(|d| d.target))
}

/// The object detail distance behind the zoom's lowering of it
/// (`crate::zoom::detail`): the value without it, and what was given.
#[derive(Default)]
struct LodZoom(Option<(f64, f64)>);

impl LodZoom {
    /// The value without the zoom, if `held` is the one last given.
    fn unzoomed(&self, held: f64) -> Option<f64> {
        self.0.and_then(|(base, out)| (held == out).then_some(base))
    }

    /// What to give for `base` at `factor` (kept as the field holds it).
    fn zoomed(&mut self, base: f64, factor: f32) -> f64 {
        let out = f64::from((base * f64::from(factor)) as f32);
        self.0 = Some((base, out));
        out
    }
}

fn bypass_game_taa() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("LARP_BYPASS_GAME_TAA").is_some_and(|v| v == "1"))
}

/// CNF larp's zero-blur workaround: keep the title's working path with the
/// minimum blur instead of leaving the picture broken with a zero input.
unsafe fn apply_motion_blur_floor(block: *mut u8) {
    static KEEP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *KEEP.get_or_init(|| std::env::var_os("LARP_MOTION_BLUR_ZERO").is_some_and(|v| v == "1")) {
        return;
    }
    static TARGETS: std::sync::OnceLock<Option<[Target; 3]>> = std::sync::OnceLock::new();
    let Some([on, limit, scale]) = *TARGETS.get_or_init(|| {
        let target = |key| SETTINGS.iter().find(|d| d.key == key).map(|d| d.target);
        Some([target("motion_blur")?, target("motion_blur_limit")?, target("motion_blur_scale")?])
    }) else { return };
    // SAFETY: these settings name fields in the caller's settings block.
    let values = unsafe { (get(block, on), get(block, limit), get(block, scale)) };
    if let (Some(o), Some(l), Some(s)) = values
        && !(o > 0.0 && l > 0.0 && s > 0.0)
    {
        // SAFETY: the fields read above are writable for this call.
        unsafe {
            put(block, on, 1.0);
            put(block, limit, 1.0);
            put(block, scale, 0.1);
        }
    }
}

/// At the entry of `frame_settings_mgr_update(manager)`, in a diagnostics
/// build: counted.
///
/// # Safety
/// `manager` must be the title's settings manager.
#[cfg(feature = "diagnostics")]
pub unsafe fn updating(manager: usize) {
    // SAFETY: the caller's.
    unsafe { count::entered(manager) };
}

/// At the entry of `frame_settings_mgr_needs_update(manager)`: a change
/// waiting to take effect in this run goes to the manager's set in a copy
/// of its current block, unless the manager holds a pending or a
/// restart-pending block of its own (then at a later frame).
///
/// The place is the title's: the manager's update is a node of a job
/// graph the title begins every frame, and this function is the node's
/// condition. With the settings file idle and nothing pending it answers
/// no and the update is not entered, which is every frame of the world;
/// the update itself is no place to hand a change over. The condition is
/// asked every frame, after the frame before's run of the graph was waited
/// for and before this one's update can be queued, so the set races with
/// no update, and its answer then has the pending flag the set raised:
/// the update commits the change in the same frame. A change of the
/// restart list needs no update (`larp_game::settings::When::Reset`).
///
/// # Safety
/// `manager` must be the title's settings manager, at the entry of its
/// update's condition.
pub unsafe fn asking(manager: usize) {
    #[cfg(feature = "diagnostics")]
    count::asked();
    // The zoom's detail distance changed since the title was last given one.
    let factor = crate::zoom::detail();
    let zoomed = factor.to_bits() != LOD_GIVEN.load(Ordering::Acquire);
    if !zoomed && !QUEUED.load(Ordering::Acquire) {
        return;
    }
    #[cfg(feature = "diagnostics")]
    count::waiting();
    let mut guard = state();
    let Some(s) = guard.as_mut() else { return };
    let Some(m) = s.manager else { return };
    // SAFETY: the manager's flag bytes (the caller; offsets of the table).
    let busy = unsafe {
        ((manager + m.pending_flag_at) as *const u8).read() != 0
            || ((manager + m.restart_flag_at) as *const u8).read() != 0
    };
    if busy {
        #[cfg(feature = "diagnostics")]
        count::held();
        return;
    }
    // Aligned as the title's own blocks; a copy the title only reads.
    let mut copy = vec![0u128; BLOCK_SIZE.div_ceil(16)];
    let block = copy.as_mut_ptr().cast::<u8>();
    // SAFETY: the manager's current block, BLOCK_SIZE bytes; written only
    // on this thread (by the apply).
    unsafe {
        std::ptr::copy_nonoverlapping((manager + m.current_at) as *const u8, block, BLOCK_SIZE)
    };
    let mut given = Vec::new();
    for o in &mut s.opts {
        let Some(pick) = o.queued.take() else {
            continue;
        };
        o.running = pick;
        if o.def.target.in_block()
            && let Some(v) = pick.map(|i| o.def.choices[i].value).or(o.title)
        {
            // SAFETY: our copy, BLOCK_SIZE bytes.
            unsafe { put(block, o.def.target, v) };
            given.push(format!("{}={}", o.def.key, o.number(v)));
        }
    }
    QUEUED.store(false, Ordering::Release);
    if zoomed && let Some(Target::Field { at, kind }) = lod_target() {
        // SAFETY: our copy, BLOCK_SIZE bytes.
        unsafe {
            let held = read(block, at, kind);
            let base = s.lod.unzoomed(held).unwrap_or(held);
            let out = s.lod.zoomed(base, factor);
            write(block, at, kind, out);
            if out != held {
                given.push(format!("lod_scale={out:.3} (zoom)"));
            }
        }
        LOD_GIVEN.store(factor.to_bits(), Ordering::Release);
    }
    drop(guard);
    if given.is_empty() {
        return;
    }
    // SAFETY: the manager's vtable and its set slot (the table); the set
    // reads the copy (frame_settings_copy into its pending block) and does
    // not keep it.
    let changed = unsafe {
        let vtable = *(manager as *const usize);
        let set: extern "system" fn(usize, usize) -> u8 =
            std::mem::transmute(*((vtable + m.set_slot) as *const usize));
        set(manager, block as usize)
    };
    #[cfg(feature = "diagnostics")]
    count::given(changed & 1 != 0);
    tracing::info!(taken = changed & 1 != 0, "settings given to the title: {}", given.join(", "));
    println!(
        "settings       given at once to the title's settings manager ({}): {}{}",
        thread(),
        given.join(", "),
        if changed & 1 != 0 {
            ""
        } else {
            "; it took no change"
        }
    );
    drop(copy);
}

/// Parses a frame-rate cap value from `LARP_FRAME_RATE` (`1..=1000`, or
/// `uncapped` / `unlimited` / `0` mapped to `1000`).
fn parse_frame_rate_value(raw: &str) -> Option<f64> {
    let t = raw.trim();
    if t.eq_ignore_ascii_case("uncapped")
        || t.eq_ignore_ascii_case("unlimited")
        || t == "0"
    {
        return Some(1000.0);
    }
    t.parse::<u32>()
        .ok()
        .filter(|r| (1..=1000).contains(r))
        .map(f64::from)
}

/// The calling thread, for the log.
fn thread() -> String {
    // SAFETY: a plain query.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    format!("thread {id}")
}

#[cfg(test)]
mod lod_zoom_tests {
    use super::LodZoom;

    #[test]
    fn zoom_steps_scale_from_the_unzoomed_value_and_restore_it() {
        let mut lod = LodZoom::default();
        assert_eq!(lod.unzoomed(1.5), None);
        assert_eq!(lod.zoomed(1.5, 1.0), 1.5);
        let half = lod.zoomed(1.5, 0.5);
        assert_eq!(half, 0.75);
        // The next step starts from the unzoomed value, not the lowered one.
        assert_eq!(lod.unzoomed(half), Some(1.5));
        // A value the title or the menu put there is its own.
        assert_eq!(lod.unzoomed(2.0), None);
        assert_eq!(lod.zoomed(1.5, 1.0), 1.5);
    }
}

#[cfg(test)]
mod frame_rate_tests {
    use super::parse_frame_rate_value;

    #[test]
    fn frame_rate_parser_accepts_custom_caps_and_uncapped() {
        assert_eq!(parse_frame_rate_value("30"), Some(30.0));
        assert_eq!(parse_frame_rate_value("75"), Some(75.0));
        assert_eq!(parse_frame_rate_value("144"), Some(144.0));
        assert_eq!(parse_frame_rate_value("1000"), Some(1000.0));
        assert_eq!(parse_frame_rate_value("uncapped"), Some(1000.0));
        assert_eq!(parse_frame_rate_value(" unlimited "), Some(1000.0));
        assert_eq!(parse_frame_rate_value("0"), Some(1000.0));
        assert_eq!(parse_frame_rate_value("1001"), None);
        assert_eq!(parse_frame_rate_value("abc"), None);
    }
}
