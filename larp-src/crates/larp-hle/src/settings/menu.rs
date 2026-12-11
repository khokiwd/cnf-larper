//! The settings menu over the game, as Darner's F1 menu looks and works, on
//! the layer's settings. F1 shows and hides it; the pages are tabs under
//! its title (Q and E, Tab, Page Up and Page Down, a pad's shoulders, or
//! Left and Right with the tabs picked turn them); Up and Down pick a row,
//! Left and Right change its value (written to the settings file at once),
//! Enter steps it on or runs the button picked; Esc or B closes. An arrow
//! held repeats. The buttons that reset everything or close the game ask
//! for a second Enter first. While it is open, and until everything is let
//! go after it closes, the title is given no pad or keyboard input
//! (`crate::modules::gameinput` gives the buttons held at each of its
//! polls).
//!
//! The mouse works it too (the pointer shows while it is open,
//! [`window_message`]): the row, button or tab under it is picked (a tab,
//! Q or E lit), and a left click changes or runs a target only when
//! released over the same target where it began (a setting's left arrow
//! steps it back, anywhere else on the row steps it on; a button that asks
//! for a second Enter asks for a second click). A right click closes. The
//! wheel scrolls the list. The title sees none of the clicks or the wheel
//! while it is open.
//!
//! Drawn by `larp_gpu::overlay::f1` (off the present's thread). Ported from
//! Darner's darner-hle/src/settings/menu.rs; its rows that the layer has no
//! option for (the switches file, the folders, the player's own options,
//! the saves) are not ported.

mod binds;

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use larp_game::settings::{Page, SETTINGS, When};
use larp_gpu::overlay::f1::{self, Rgb, Row, View, theme};
use larp_gpu::overlay::perf;

use super::install::{self, Kind};
use super::{Pick, QUEUED, State, save, state};

/// The menu's actions, as bits of what is held.
pub const UP: u32 = 1;
pub const DOWN: u32 = 2;
pub const LEFT: u32 = 4;
pub const RIGHT: u32 = 8;
pub const CONFIRM: u32 = 0x10;
pub const BACK: u32 = 0x20;
pub const PREV_PAGE: u32 = 0x40;
pub const NEXT_PAGE: u32 = 0x80;
pub const TOGGLE: u32 = 0x100;
/// Not an action: a pad gave some of what is held (the hints then name the
/// pad's buttons).
pub const PAD: u32 = 0x200;

const DIRECTIONS: u32 = UP | DOWN | LEFT | RIGHT;
/// A direction held repeats after this, then this often (Darner's).
const REPEAT_AFTER: Duration = Duration::from_millis(300);
const REPEAT_EVERY: Duration = Duration::from_millis(60);

/// The box's title.
const TITLE: &str = "LARPER SETTINGS";

/// The pages, in the tabs' order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tab {
    /// The picture and the window: size, upscaling, frame rate, anti-aliasing, gamma, HDR, full screen.
    Display,
    /// Mouse and keyboard: sensitivity, button prompts, the key bindings.
    Controls,
    /// The graphics settings a PC game has.
    Graphics,
    /// Memory budgets, texture distances, sample counts and the like.
    AdvancedGraphics,
    Effects,
}

const TABS: [(Tab, &str); 5] = [
    (Tab::Display, "DISPLAY"),
    (Tab::Controls, "CONTROLS"),
    (Tab::Graphics, "GRAPHICS SETTINGS"),
    (Tab::AdvancedGraphics, "ADVANCED GRAPHICS SETTINGS"),
    (Tab::Effects, "POST-FX"),
];

/// A row of a page: the option it changes (by its key), its name and what
/// it does (in capitals, as Darner's).
struct Item {
    key: &'static str,
    tab: Tab,
    label: String,
    about: String,
    /// Starts a group on its page: a space above it.
    gap: bool,
}

/// The rows the layer names itself, in Darner's words where Darner had the
/// row; every other option of the settings file is on its page's tab
/// (`Page::Untested`'s on ADVANCED).
#[rustfmt::skip]
const ROWS: &[(Tab, &str, &str, &str)] = &[
    (Tab::AdvancedGraphics, "field_of_view", "FIELD OF VIEW",
     "THE CAMERA'S FIELD OF VIEW AS A PERCENT OF THE GAME'S OWN (100% IS NATIVE), ON FOOT AND DRIVING. CONFLICTS WITH WORLDSMITHS FOV SLIDER. FROM WORLDSMITH BY WORLDSMITHH. TAKES EFFECT AT ONCE."),
    (Tab::Controls, "kiroshi_zoom", "KIROSHI OPTICS ZOOM",
     "ON: HOLD L2/LT AND PRESS THE D-PAD UP TO ZOOM IN, DOWN TO ZOOM OUT (1.5X, 2.5X, 4X, 6X); LET GO OF L2/LT TO RETURN. THE RIGHT STICK AIMS A LITTLE SLOWER WHILE ZOOMED (NO SLOWER PAST THE SECOND STEP, 2.5X), AND THE GAME IS NOT GIVEN THOSE TWO D-PAD PRESSES WHILE L2/LT IS HELD. THE IDEA IS FROM THE KIROSHI OPTICS OF CYBERPUNK 2077 BY CD PROJEKT RED. TAKES EFFECT AT ONCE."),
    (Tab::Controls, "kiroshi_zoom_detail", "ZOOM PERFORMANCE",
     "ON: WHILE KIROSHI OPTICS ZOOM IS ZOOMED IN, THE OBJECT DETAIL DISTANCE IS LOWERED, MORE AT EACH STEP (TO ABOUT 0.8, 0.65, 0.5 AND 0.4 OF YOUR SETTING), FOR BETTER FRAME RATES. DISTANT OBJECTS LOOK LESS DETAILED THROUGH THE ZOOM. TAKES EFFECT AT ONCE."),
    (Tab::Controls, "full_ads", "FULL ADS IN FIRST PERSON",
     "ON: HOLDING L2/LT IN FIRST PERSON GOES STRAIGHT DOWN THE SIGHTS; THE RIGHT STICK CLICK THAT DOES IT IS PRESSED FOR YOU, ONCE EACH TIME YOU AIM. THE GAME GETS THAT CLICK WHENEVER L2/LT IS HELD IN FIRST PERSON, IN A VEHICLE TOO. CONTROLLER ONLY. TAKES EFFECT AT ONCE."),
    (Tab::Controls, "first_person", "FIRST-PERSON VIEW BUTTON",
     "OPTS IN TO THE VIEW BUTTON (THE TOUCHPAD CLICK) AS A FOURTH STEP AFTER THE GAME'S THREE CAMERA VIEWS: FIRST PERSON. WARNING: THE CLICK CYCLE ONLY COUNTS CLICKS, IT CANNOT SEE WHICH OF THE GAME'S THREE VIEWS IS ON. LOADING A SAVE, OR CHANGING THE VIEW ANOTHER WAY, THROWS THE COUNT OFF, AND CLICKS IN GAME MENUS ARE COUNTED TOO. SETTING THE FOV USING THE GAMES OWN CAMERA SWITCH, (THE BOTTOM ARROW ON THE D-PAD) WILL LET YOU ADJUST ACCORDINGLY TO THE CLICK COUNT. CONFLICTS WITH WORLDSMITHS FIRST PERSON TOGGLE. THE METHOD IS FROM WORLDSMITH BY WORLDSMITHH. TAKES EFFECT AT ONCE."),
    (Tab::AdvancedGraphics, "ray_reconstruction", "RAY RECONSTRUCTION",
     "ON: NVIDIA DLSS RAY RECONSTRUCTION REPLACES DLSS UPSCALING AND DENOISES THE PICTURE TOO. NEEDS THE UPSCALER SET TO DLSS AND AN RTX CARD. TAKES EFFECT AT ONCE."),
    (Tab::AdvancedGraphics, "preload_shaders", "PRELOAD SHADERS",
     "ON: THE PIPELINES THE GAME MADE IN EARLIER RUNS ARE MADE BEFORE IT STARTS, IN A WINDOW SHOWING HOW FAR IT IS (PLAY NOW STARTS THE GAME AT ONCE), SO THE GAME DOES NOT STUTTER MAKING THEM. OFF: THEY ARE MADE WHILE THE GAME WAITS AT ITS MENU."),
    (Tab::Display, "upscaler", "UPSCALER",
     "WHAT UPSCALES THE PICTURE: NVIDIA DLSS (RTX), OR AMD FSR (FSR 4 ON THE CARDS THAT HAVE IT). THE GAME DRAWS A SMALLER PICTURE THAT IS UPSCALED. OFF: THE GAME'S OWN."),
    (Tab::Display, "upscaler_mode", "DLSS/FSR MODE",
     "DLSS (RTX) OR FSR 4 (AMD): THE GAME DRAWS A SMALLER PICTURE THAT IS UPSCALED. QUALITY LOOKS BEST, PERFORMANCE IS FASTER."),
    (Tab::Display, "upscaler_sharpening", "SHARPEN AMOUNT",
     "SHARPENS THE UPSCALED PICTURE: FSR'S OWN UNDER FSR, NIS UNDER DLSS. HIGHER IS SHARPER. ONLY WITH DLSS OR FSR ON."),
    (Tab::Display, "color_lut", "COLOR LUT",
     "A COLOUR GRADE ON THE 3D PICTURE, NOT THE HUD. AGX-HDR1000 SHIPS WITH THE GAME. .CUBE FILES IN BIN\\LUTS: .LOG.PQ (HDR10 OUT), .LOG, .DI (DAVINCI), .RAW AND PLAIN ONES (SEE LUTS\\README.TXT). THEY NEED HDR ON, AND THE HUD THEN APPEARS IN SDR. LOG-C3 SENDS THE LOG CODE VALUES THEMSELVES, SO AN HDR SCREENSHOT HOLDS THE EXACT LOG FOR GRADING."),
    (Tab::Display, "reflex", "NVIDIA REFLEX",
     "CUTS INPUT LAG BY PACING CPU SUBMISSION TO THE GPU AND BYPASSING EXTRA FRAME QUEUEING. HELPS GPU-BOUND PLAY, RAY TRACING AND FRAME GEN. BOOST KEEPS GPU CLOCKS UP."),
    (Tab::Display, "frame_rate", "FRAME RATE CAP",
     "THE MOST FRAMES A SECOND SHOWN. 30 IS WHAT THE GAME RUNS AT ON THE CONSOLE. A CAP KEEPS FRAMES EVEN AND THE CARD COOLER. NONE: AS MANY AS THE PC MAKES."),
    (Tab::Graphics, "texture_detail", "TEXTURE QUALITY",
     "LESS VIDEO MEMORY, BLURRIER UP CLOSE: STREAMED TEXTURES ONE OR TWO LEVELS COARSER. FOR A CARD WHOSE MEMORY FILLS."),
    (Tab::Display, "frame_generation", "FRAME GENERATION",
     "ADDS FRAMES MADE BETWEEN THE GAME FRAMES: SMOOTHER MOTION, A LITTLE MORE DELAY ON YOUR INPUT. 2X SHOWS TWICE THE FRAMES. 3X AND MORE NEED AN RTX 50 CARD."),
    (Tab::Display, "frame_generator", "FRAME GEN TYPE",
     "WHICH FRAME GENERATION: NVIDIA DLSS (RTX 40 AND LATER) OR AMD FSR. EITHER WORKS WITH EITHER UPSCALER. A CHANGE TO OR FROM DLSS TAKES EFFECT AT THE NEXT START."),
    (Tab::Effects, "vignette", "VIGNETTE",
     "OFF: THE PICTURE'S VIGNETTE IS LEFT OUT. PHOTO MODE ONLY: NONE IN PLAY, KEPT IN PHOTO MODE. TAKES EFFECT AT ONCE."),
    (Tab::Effects, "aim_vignette", "AIM AND SPEED VIGNETTE",
     "OFF: NONE WHEN AIMING OR MOVING FAST; EXPOSURE STAYS TOO. PHOTO MODE ONLY: NONE IN PLAY."),
    (Tab::Effects, "dark_edges", "DARK SCREEN EDGES",
     "OFF: TOP, BOTTOM AND SIDES ARE NOT DARKENED. PHOTO MODE ONLY: NONE IN PLAY, KEPT IN PHOTO MODE. TAKES EFFECT AT ONCE."),
    (Tab::Effects, "screen_overlay", "SCREEN OVERLAY",
     "OFF: NO FULL-SCREEN TEXTURE OVER THE PICTURE. EXPERIMENT AGAINST A DARK BAND AT THE TOP. PHOTO MODE ONLY: NONE IN PLAY, KEPT IN PHOTO MODE. TAKES EFFECT AT ONCE."),
    (Tab::Effects, "lens_flare", "LENS FLARE",
     "OFF: NO LENS FLARE. PHOTO MODE ONLY: NONE IN PLAY, KEPT IN PHOTO MODE."),
    (Tab::Effects, "depth_of_field", "DEPTH OF FIELD",
     "OFF: NO BLUR OF WHAT IS NEARER OR FARTHER THAN THE FOCUS. PHOTO MODE ONLY: NONE IN PLAY, KEPT IN PHOTO MODE. TAKES EFFECT AT ONCE."),
    (Tab::Effects, "heat_haze", "HEAT HAZE",
     "OFF: NO SHIMMER OVER HOT GROUND AND EXHAUSTS, AND NO HAZE SCATTERING (AGAINST SOFT DISTANT OBJECTS). PHOTO MODE ONLY: NONE IN PLAY, KEPT IN PHOTO MODE."),
    (Tab::Effects, "bloom", "BLOOM",
     "OFF: NO GLOW AROUND BRIGHT THINGS. PHOTO MODE ONLY: NONE IN PLAY, KEPT IN PHOTO MODE. TAKES EFFECT AT ONCE."),
    (Tab::Effects, "chromatic_aberration", "CHROMATIC ABERRATION",
     "OFF: NO COLOURED FRINGES TOWARD THE EDGES OF THE SCREEN; THE LENS DISTORTION STAYS. PHOTO MODE ONLY: NONE IN PLAY, KEPT IN PHOTO MODE. TAKES EFFECT AT ONCE."),
    (Tab::AdvancedGraphics, "taa", "TEMPORAL ANTI-ALIASING",
     "THE GAME'S TAA: 0 TURNS IT OFF, 1 IS THE GAME'S OWN."),
    (Tab::AdvancedGraphics, "gamma", "GAMMA",
     "THE PICTURE'S GAMMA: 15 IS THE GAME'S OWN, LOWER IS DARKER."),
    (Tab::Display, "resolution", "RESOLUTION",
     "THE SIZE THE GAME RENDERS AND SHOWS ITS WINDOW AT. NEXT START."),
    (Tab::AdvancedGraphics, "scaling_mode", "RENDER SCALE",
     "THE GAME'S OWN RENDER SIZE AS A PART OF THE OUTPUT SIZE; WHILE DLSS OR FSR UPSCALES, ITS SIZE IS USED INSTEAD."),
    (Tab::Graphics, "texture_streaming_quality", "TEXTURE STREAMING",
     "HOW MUCH TEXTURE DETAIL THE GAME STREAMS IN AS YOU MOVE. LOW: THE LEAST, USING THE LEAST VRAM, BUT TEXTURES NEAR YOU STAY BLURRY LONGER AND POP IN LATE. MEDIUM: A BALANCE. HIGH: SHARPER TEXTURES SOONER, USING MORE VRAM. ULTRA: THE SHARPEST TEXTURES AT ONCE AND THE MOST VRAM; ON A CARD WITH LITTLE MEMORY IT CAN FILL VRAM AND STUTTER.."),
    (Tab::Display, "hdr", "HDR OUTPUT",
     "ON: THE GAME RENDERS HDR FOR YOUR SCREEN'S BRIGHTNESS, AND THE INTERFACE AND PANELS ARE BROUGHT INTO HDR. TURN ON HDR IN WINDOWS FIRST."),
    (Tab::Display, "aspect_ratio", "ASPECT RATIO",
     "THE SHAPE OF THE PICTURE AT 1440 LINES: 16:9, 16:10, 21:9 (ULTRAWIDE), 32:9 (SUPER ULTRAWIDE) OR 4:3, WITH THE GAME'S MENUS AND HUD LAID OUT FOR IT. AUTO TAKES YOUR MONITOR'S SHAPE. REPLACES THE RESOLUTION'S SIZE. NEXT START."),
    (Tab::Controls, "button_prompts", "ON-SCREEN BUTTON PROMPTS",
     "THE PICTURES OF THE GAME'S BUTTON PROMPTS: XBOX BUTTONS (THE GAME'S OWN), A PLAYSTATION PAD'S SYMBOLS, OR KEYBOARD KEYS. NEXT START."),
    (Tab::Controls, "raw_mouse_input", "RAW MOUSE INPUT",
     "ON: YOUR MOUSE MOVEMENT TURNS THE CAMERA 1:1, WITH NO STICK, DEAD ZONE, SMOOTHING OR ACCELERATION. OFF: THE MOUSE MOVES THE CONTROLLER'S RIGHT STICK INSTEAD. TAKES EFFECT AT ONCE."),
    (Tab::Controls, "mouse_smoothing", "MOUSE SMOOTHING",
     "LOW OR HIGH: YOUR MOUSE MOVEMENT IS SPREAD OVER A FEW FRAMES, SO THE CAMERA STARTS, STOPS AND TURNS EVENLY, AS WITH A STICK. TRY IT IF THE CAMERA STUTTERS OR YOUR CHARACTER DISTORTS WITH FRAME GENERATION. THE CAMERA TURNS AS FAR AS WITHOUT IT, A LITTLE LATER. ONLY WITH RAW MOUSE INPUT ON. TAKES EFFECT AT ONCE."),
    (Tab::Controls, "mouse_sensitivity", "MOUSE SENSITIVITY",
     "HOW FAR THE CAMERA TURNS FOR THE MOUSE'S MOVE, AS A MULTIPLE OF THE 1:1 AIM (1X IS THE BASE). TAKES EFFECT AT ONCE."),
    (Tab::Display, "fullscreen", "FULLSCREEN",
     "OFF: A WINDOW (ALT+ENTER STILL SWITCHES). ON: A BORDERLESS WINDOW OVER THE SCREEN FROM THE START, THE PICTURE KEEPING ITS SHAPE WITH BLACK BARS WHERE THE SCREEN DIFFERS. STRETCHED: THE PICTURE FILLS THE SCREEN. NEXT START."),
    (Tab::AdvancedGraphics, "sync_interval", "SYNC INTERVAL",
     "HOW MANY SCREEN REFRESHES A FRAME WAITS FOR (THE GAME'S VSYNC)."),
];

/// A text of the settings file's in Darner's style: in capitals, saying
/// "the game" where the file says "the title".
fn darner_style(text: &str) -> String {
    text.to_ascii_uppercase()
        .replace("(TITLE'S)", "(THE GAME'S)")
        .replace("THE TITLE", "THE GAME")
        .replace("TITLE'S", "GAME'S")
}

/// The untested options that are not the usual graphics settings of a PC
/// game: memory budgets, texture distances, sample counts, caps, queues.
/// The other untested options are on GRAPHICS SETTINGS.
const ADVANCED_GRAPHICS: &[&str] = &[
    "tree_tessellation_enabled",
    "imposter_quality",
    "water_reflection_ssr",
    "water_tessellation_quality",
    "map_msaa",
    "vrs_enabled",
    "timecycle_quality",
    "lod_scale",
    "grass_lod",
    "fur_display_quality",
    "deepsurface_quality",
    "alpha_transmission",
    "async_compute_enabled",
    "transfer_queues_enabled",
    "bvh_quality",
    "decoration_resolution_shift",
    "hair_gpu_memory_budget",
    "tex_lod_scale_global",
    "tex_lod_scale_mat_high",
    "tex_lod_scale_mat_med",
    "tex_lod_scale_mat_low",
    "tex_lod_scale_buildings",
    "tex_lod_scale_objects",
    "tex_lod_scale_hd",
    "tex_lod_scale_orphan_hd",
    "tex_lod_scale_lod",
    "tex_lod_scale_slod1",
    "tex_lod_scale_slod2",
    "tex_lod_scale_slod3",
    "tex_lod_scale_slod4",
    "small_cull_threshold",
    "max_tex_upgrades_per_frame",
    "lens_flares_screen_res_div_exponent",
    "ped_max_texture_quality",
    "ped_prop_max_texture_quality",
    "vehicle_max_texture_quality",
    "weapon_max_texture_quality",
    "vehicle_lod_bias",
    "vehicle_hd_count",
    "sharpen_intensity",
    "ssro_sample_count",
    "volumetrics_raymarch_resolution_unclamped",
    "water_reflection_res_x",
    "water_reflection_res_y",
    "manual_mip_bias",
    "damage_models_enabled",
    "shadow_alpha_shadow_quality",
    "world_height_shadow_quality",
    "water_simulation_quality",
    "water_surface_wave_sim_quality",
    "directional_screen_space_shadow_quality",
];

/// Every row: [`ROWS`], then the settings file's other options (not one
/// given at the launch alone) on their page's tab.
fn items() -> &'static [Item] {
    static ITEMS: OnceLock<Vec<Item>> = OnceLock::new();
    ITEMS.get_or_init(|| {
        // `desired_fps` and `texture_quality` have no reader in the title: no
        // row for them (TEXTURE QUALITY is `texture_detail`'s). `haze_scatter`
        // goes with HEAT HAZE's row.
        // Nor for options of DelusionFix's that this menu does not carry; its
        // file still takes them.
        let shown = |s: &larp_game::settings::Setting| {
            !s.at_launch()
                && !matches!(s.key, "desired_fps" | "texture_quality" | "haze_scatter")
                && !matches!(s.key, "language" | "hud_placement" | "hud_scale")
                && !s.key.starts_with("motion_blur")
        };
        let mut all: Vec<Item> = ROWS
            .iter()
            .filter(|(_, key, ..)| SETTINGS.iter().any(|s| s.key == *key && shown(s)))
            .map(|&(tab, key, label, about)| Item { key, tab, label: label.to_owned(), about: about.to_owned(), gap: false })
            .collect();
        for s in SETTINGS.iter().filter(|s| shown(s)) {
            if ROWS.iter().any(|(_, key, ..)| *key == s.key) {
                continue;
            }
            let (tab, about) = match s.page {
                Page::Untested => (
                    if ADVANCED_GRAPHICS.contains(&s.key) { Tab::AdvancedGraphics } else { Tab::Graphics },
                    darner_style(s.about),
                ),
                Page::Effects => (Tab::Effects, darner_style(s.about)),
                Page::Picture => (Tab::Display, darner_style(s.about)),
            };
            all.push(Item { key: s.key, tab, label: darner_style(s.label), about, gap: false });
        }
        all.push(Item { key: WARNING, tab: Tab::Graphics, label: String::new(), about: String::new(), gap: false });
        all.push(Item {
            key: KEY_BINDINGS,
            tab: Tab::Controls,
            label: "KEY BINDINGS".to_owned(),
            about: "ENTER OPENS THE KEY BINDINGS PAGE: THE KEYS AND MOUSE BUTTONS OF EACH ACTION FOR MOUSE AND KEYBOARD, SET BY PRESSING THEM. KEPT IN BINDINGS.INI NEXT TO THE SETTINGS FILE.".to_owned(),
            gap: false,
        });
        for (key, label, about) in INSTALLERS {
            all.push(Item { key, tab: Tab::AdvancedGraphics, label: (*label).to_owned(), about: (*about).to_owned(), gap: false });
        }
        // The order of a page: the listed ones first, in the order given.
        let rank = |it: &Item| -> usize {
            let order: &[&str] = match it.tab {
                Tab::Display => DISPLAY_ORDER,
                Tab::Graphics => GRAPHICS_FIRST,
                Tab::AdvancedGraphics => ADVANCED_FIRST,
                Tab::Controls => CONTROLS_ORDER,
                _ => &[],
            };
            order.iter().position(|k| *k == it.key).unwrap_or(usize::MAX)
        };
        all.sort_by_key(|it| (it.tab as u8, rank(it)));
        // A space above the first row of each group; the long pages of
        // untested options get one every few rows.
        let mut counts = [0usize; 5];
        for it in &mut all {
            let n = &mut counts[it.tab as usize];
            let auto = matches!(it.tab, Tab::Graphics | Tab::AdvancedGraphics) && *n > 0 && *n % 6 == 0;
            it.gap = *n > 0 && (GROUP_STARTS.contains(&it.key) || auto);
            *n += 1;
        }
        all
    })
}

/// DISPLAY's rows in order.
const DISPLAY_ORDER: &[&str] = &[
    "resolution", "aspect_ratio", "fullscreen", "hdr", "color_lut", "upscaler", "upscaler_mode", "upscaler_sharpening",
    "frame_rate", "reflex", "frame_generation", "frame_generator",
];
/// CONTROLS' rows in order.
const CONTROLS_ORDER: &[&str] = &["raw_mouse_input", "mouse_smoothing", "mouse_sensitivity", "button_prompts", "first_person", "full_ads", "kiroshi_zoom", "kiroshi_zoom_detail", KEY_BINDINGS];
/// The installers at the foot of ADVANCED GRAPHICS SETTINGS (not options of the file).
#[rustfmt::skip]
const INSTALLERS: &[(&str, &str, &str)] = &[
    (install::RESHADE, "RESHADE WITH ADD-ON SUPPORT INSTALLER",
     "INSTALLS RESHADE 6.8.0 WITH ADD-ON SUPPORT: ENTER DOWNLOADS THE OFFICIAL INSTALLER FROM RESHADE.ME (CHECKED BY ITS SHA-256), TAKES ITS 64-BIT DLL OUT (THE INSTALLER IS NEVER RUN) AND PUTS IT IN BIN AS DXGI.DLL. AN EARLIER DXGI.DLL IS KEPT AS DXGI.DLL.LARP-BACKUP. START THE GAME AGAIN, THEN HOME OPENS RESHADE."),
    (install::PRESET, "ANTI PISS FILTER SHADER",
     "INSTALLS THE ANTI PISS FILTER RESHADE PRESET FROM GITHUB.COM/KHOKIWD/ANTIURINEFILTER WITH THE SHADER PACKS IT USES: GSHADE-SHADERS (HALATION) AND QUINT (LIGHTROOM), AND PROD80'S, SWEETFX'S AND RESHADE'S OWN FILES FOR ITS OTHER EFFECTS. A PACK ALREADY IN BIN\\RESHADE-SHADERS IS KEPT; AN EARLIER RESHADEPRESET.INI IS KEPT AS RESHADEPRESET.INI.LARP-BACKUP. NEEDS RESHADE."),
    (install::DLSS, "DLSS 5 (MUST PROVIDE YOUR OWN FILES)",
     "INSTALLS DLSS 5 USING FILES THE PLAYER PROVIDES. CREATE A FOLDER NAMED DLSS-5-FILES IN BIN (NEXT TO LARP.EXE) AND DROP THE REQUIRED FILES IN IT: NVNGX_DLSSNR.DLL AND RENODX-DLSS5.ADDON64. TO GET THEM, CHECK OUT THE RENODX DISCORD. THE DLL MUST CARRY NVIDIA'S SIGNATURE; THE ADD-ON IS A COMMUNITY BUILD, SO USE ONLY FILES YOU TRUST. GREYED OUT UNTIL RESHADE IS INSTALLED."),
];
/// The row that opens `bindings.ini` (not an option of the file).
const KEY_BINDINGS: &str = "key_bindings";
/// The notice under each POST-FX row's description.
const POSTFX_NOTICE: &str = "Even though changes should apply instantly, a restart is recommended before reporting issues.";

/// The warning box at the top of GRAPHICS SETTINGS: a row that is not picked.
const WARNING: &str = "untested_warning";
const WARNING_TEXT: &str = "Settings higher or lower than PS5 and PS5 Pro are untested.";
/// The first rows of GRAPHICS SETTINGS and of ADVANCED GRAPHICS SETTINGS.
const GRAPHICS_FIRST: &[&str] = &[WARNING, "texture_detail", "texture_streaming_quality"];
const ADVANCED_FIRST: &[&str] = &["preload_shaders", "ray_reconstruction", "gamma", "sync_interval", "taa", "scaling_mode"];
/// Rows that start a group on their page (a space and a line above).
const GROUP_STARTS: &[&str] = &["upscaler", "frame_rate", "frame_generation", "lens_flare", "texture_streaming_quality", "gamma", KEY_BINDINGS, install::RESHADE];

/// The buttons, on every page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Reset,
    Close,
    SaveQuit,
    Save,
    SaveRestart,
}

#[rustfmt::skip]
const ACTIONS: [(Action, &str, &str, Rgb); 5] = [
    (Action::Reset, "RESET ALL TO DEFAULTS",
     "EVERY SETTING OF EVERY PAGE BACK TO ITS DEFAULT, WRITTEN AT ONCE. SOME APPLY AT THE NEXT START. YOUR GAME SAVES ARE KEPT.", theme::AMBER),
    (Action::Close, "CLOSE", "CLOSES THIS MENU. CHANGES ARE SAVED AS YOU MAKE THEM.", theme::LABEL),
    (Action::SaveQuit, "SAVE AND CLOSE GAME",
     "SAVES THESE SETTINGS AND CLOSES THE GAME. PROGRESS SINCE YOUR LAST GAME SAVE IS LOST.", theme::PINK),
    (Action::Save, "SAVE FOR NEXT START",
     "SAVES THESE SETTINGS FOR THE NEXT START. EACH CHANGE IS SAVED AS YOU MAKE IT TOO: THIS ONLY MAKES SURE.", theme::CYAN),
    (Action::SaveRestart, "SAVE AND RESTART",
     "SAVES THESE SETTINGS, CLOSES THE GAME AND STARTS IT AGAIN, SO THE ONES THAT APPLY AT THE NEXT START DO. PROGRESS SINCE YOUR LAST GAME SAVE IS LOST.", theme::AMBER),
];

/// The second Enter each of these asks for.
fn confirm_text(action: Action) -> Option<&'static str> {
    match action {
        Action::Reset => Some("ENTER AGAIN: EVERY SETTING BACK TO ITS DEFAULT"),
        Action::SaveQuit => Some("ENTER AGAIN: SAVE AND CLOSE THE GAME"),
        Action::SaveRestart => Some("ENTER AGAIN: SAVE AND RESTART THE GAME"),
        _ => None,
    }
}

/// What is picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Line {
    /// The tabs.
    #[default]
    Tabs,
    /// A row, by its place in [`items`].
    Item(usize),
    /// A button, by its place in [`ACTIONS`].
    Action(usize),
}

#[derive(Default)]
pub(super) struct Menu {
    open: bool,
    tab: usize,
    at: Line,
    /// The first of the page's rows shown.
    top: usize,
    /// The list's place as drawn, in rows: eases to `top` ([`ease`]).
    pos: f32,
    /// The page `pos` is of (a page turned snaps it).
    pos_tab: usize,
    /// The scroll bar's thumb is held by the mouse.
    drag: bool,
    /// The box itself is held, to be moved.
    moving: bool,
    /// When the list's glide was last moved on (none while it rests).
    eased: Option<Instant>,
    /// What was held at the last poll.
    held: u32,
    /// The direction repeating and when it repeats next.
    repeat: Option<(u32, Instant)>,
    /// Closed, and the title gets nothing until all is let go.
    swallow: bool,
    /// The foot's line: what was done, or asks.
    note: String,
    /// The button that asks for a second Enter.
    armed: Option<Action>,
    /// A pad drove the menu last.
    pad: bool,
    /// Where the mouse was at the last poll (the window's client area): a
    /// row is picked under it only when it moves.
    last_cursor: Option<(i32, i32)>,
    /// The tab (or the Q or E box) under the mouse ([`f1::View::hover_tab`]).
    hover_tab: Option<usize>,
    /// What the left button went down on, until it is let go.
    press: Option<Press>,
    /// The upscaler picked and not applied yet.
    staged: Option<Pick>,
    /// A corner of the box is held, to resize it.
    sizing: bool,
    /// The performance panel (F3) is held, to be moved.
    moving_stats: bool,
    /// A corner of the performance panel is held, to resize it.
    sizing_stats: bool,
    /// The mouse is on the Apply button.
    hover_apply: bool,
    /// The KEY BINDINGS page, shown in the pages' place.
    bind: Option<binds::Page>,
}

/// A target of the mouse on the page it was on: a click is made only when
/// the button goes up on the same one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Press {
    tab: usize,
    hit: f1::Hit,
}

/// The menu's share of a poll of the input: `held`, the actions held now
/// (with [`PAD`] if a pad gave some), and whether anything at all is
/// pressed. True if the title is to get no input from this poll.
pub fn input(held: u32, anything: bool) -> bool {
    let mut guard = state();
    let Some(s) = guard.as_mut() else {
        return false;
    };
    let pad = held & PAD != 0;
    let held = held & !PAD;
    let pressed = held & !s.menu.held;
    s.menu.held = held;
    if pressed & TOGGLE != 0 {
        if s.menu.open {
            close(s);
        } else {
            open(s);
            s.menu.pad = pad;
            show(s);
        }
        return true;
    }
    if !s.menu.open {
        if s.menu.swallow && anything {
            return true;
        }
        s.menu.swallow = false;
        return false;
    }
    let now = Instant::now();
    let mut act = pressed;
    match s.menu.repeat {
        _ if pressed & DIRECTIONS != 0 => {
            let d = pressed & DIRECTIONS;
            s.menu.repeat = Some((d & d.wrapping_neg(), now + REPEAT_AFTER));
        }
        Some((d, _)) if held & d == 0 => s.menu.repeat = None,
        Some((d, at)) if now >= at => {
            act |= d;
            s.menu.repeat = Some((d, now + REPEAT_EVERY));
        }
        _ => {}
    }
    let mut redraw = false;
    // A key waited for takes the poll: its presses are not the menu's.
    if let Some(drawn) = binds::capture(s, act) {
        if drawn {
            show(s);
        }
        return true;
    }
    if act != 0 {
        s.menu.pad = pad;
        act_on(s, act);
        redraw = true;
    }
    if s.menu.open {
        redraw |= mouse(s);
        redraw |= ease(s);
    }
    if redraw && s.menu.open {
        show(s);
    }
    true
}

fn open(s: &mut State) {
    s.menu.open = true;
    s.menu.swallow = false;
    s.menu.note.clear();
    s.menu.armed = None;
    s.menu.press = None;
    s.menu.hover_tab = None;
    s.menu.hover_apply = false;
    s.menu.staged = None;
    s.menu.bind = None;
    s.menu.sizing = false;
    s.menu.moving_stats = false;
    s.menu.sizing_stats = false;
    perf::release_corner();
    s.menu.pos = s.menu.top as f32;
    s.menu.drag = false;
    s.menu.moving = false;
    // The row under a mouse that has not moved since is not picked.
    s.menu.last_cursor = larp_gpu::overlay::cursor_client().map(|(x, y, ..)| (x, y));
    CLICKS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    WHEEL.store(0, Ordering::Relaxed);
    OPEN.store(true, Ordering::Release);
    refresh_cursor();
}

fn close(s: &mut State) {
    s.menu.open = false;
    s.menu.repeat = None;
    s.menu.note.clear();
    s.menu.armed = None;
    s.menu.swallow = true;
    s.menu.press = None;
    s.menu.hover_tab = None;
    s.menu.hover_apply = false;
    s.menu.staged = None;
    s.menu.last_cursor = None;
    CURSOR.store(0, Ordering::Relaxed);
    OPEN.store(false, Ordering::Release);
    CLICKS.lock().unwrap_or_else(|e| e.into_inner()).clear();
    WHEEL.store(0, Ordering::Relaxed);
    f1::hide();
    refresh_cursor();
}

/// The rows of the page shown, by their place in [`items`].
fn page_items(tab: usize) -> Vec<usize> {
    let tab = TABS[tab % TABS.len()].0;
    items().iter().enumerate().filter(|(_, i)| i.tab == tab).map(|(n, _)| n).collect()
}

/// The page's lines in the order Up and Down go through them: the tabs, the
/// rows, the buttons.
fn page_lines(tab: usize) -> Vec<Line> {
    std::iter::once(Line::Tabs)
        .chain(page_items(tab).into_iter().filter(|&i| items()[i].key != WARNING).map(Line::Item))
        .chain((0..ACTIONS.len()).map(Line::Action))
        .collect()
}

fn act_on(s: &mut State, act: u32) {
    if s.menu.bind.is_some() {
        binds::act(s, act);
        return;
    }
    // Only an Enter right after the first one does what asks for it.
    let armed = s.menu.armed.take();
    if act & (PREV_PAGE | NEXT_PAGE) != 0 {
        turn(s, if act & PREV_PAGE != 0 { -1 } else { 1 });
        return;
    }
    let lines = page_lines(s.menu.tab);
    let at = lines.iter().position(|l| *l == s.menu.at).unwrap_or(0);
    let n = lines.len();
    if act & (UP | DOWN) != 0 {
        s.menu.note.clear();
        s.menu.at = lines[if act & UP != 0 { (at + n - 1) % n } else { (at + 1) % n }];
        follow(s);
        return;
    }
    if act & (LEFT | RIGHT) != 0 {
        let step = if act & LEFT != 0 { -1 } else { 1 };
        match s.menu.at {
            Line::Tabs => turn(s, step),
            Line::Item(i) => change(s, i, step),
            // The buttons lie side by side: Left and Right go from one to the next.
            Line::Action(a) => {
                s.menu.at = Line::Action((a as isize + step).rem_euclid(ACTIONS.len() as isize) as usize);
                s.menu.note.clear();
            }
        }
        return;
    }
    if act & CONFIRM != 0 {
        match s.menu.at {
            Line::Tabs => turn(s, 1),
            // Enter applies an upscaler picked.
            Line::Item(i) if items()[i].key == STAGED && s.menu.staged.is_some() => apply(s),
            Line::Item(i) => change(s, i, 1),
            Line::Action(a) => run(s, ACTIONS[a].0, armed),
        }
        return;
    }
    if act & BACK != 0 {
        close(s);
    }
}

/// Turns to the page `step` from the one shown, the tabs picked.
fn turn(s: &mut State, step: isize) {
    s.menu.tab = (s.menu.tab as isize + step).rem_euclid(TABS.len() as isize) as usize;
    s.menu.at = Line::Tabs;
    s.menu.top = 0;
    s.menu.staged = None;
    s.menu.note.clear();
}

/// The list moves only as far as it must to show the row picked.
fn follow(s: &mut State) {
    if let Line::Item(i) = s.menu.at {
        let rows = page_items(s.menu.tab);
        if let Some(at) = rows.iter().position(|&r| r == i) {
            s.menu.top = s.menu.top.clamp(0, at);
            while s.menu.top < at && s.menu.top + visible(&rows, s.menu.top) <= at {
                s.menu.top += 1;
            }
            s.menu.top = s.menu.top.min(max_top(&rows));
            if at == 1 && items()[rows[0]].key == WARNING {
                s.menu.top = 0;
            }
        }
    }
}

// --- The rows' values ---

/// The option of the settings' state with `key`.
fn opt_of(s: &State, key: &str) -> Option<usize> {
    s.opts.iter().position(|o| o.def.key == key)
}

/// The choices of an on/off option: its off and its on, by place, if it
/// has two values 0 and not 0.
fn on_off(choices: &[larp_game::settings::Choice]) -> Option<(usize, usize)> {
    if choices.len() != 2 {
        return None;
    }
    let off = choices.iter().position(|c| c.value == 0.0)?;
    Some((off, 1 - off))
}

/// The choice the layer's own default of `def` is, if it is one of them.
fn default_choice(def: &larp_game::settings::Setting) -> Option<usize> {
    let ours = def.target.layer_default()?;
    def.choices.iter().position(|c| c.text.eq_ignore_ascii_case(ours))
}

/// The choice that is the title's own value of option `o`, for a field of
/// the title's settings: the row shows it marked "(THE GAME)" and starts
/// there, in place of an extra "the game" entry beside the choices.
fn title_choice(s: &State, o: usize) -> Option<usize> {
    let opt = &s.opts[o];
    // A switch has its own display (on or off, the title's value when none is set).
    if !matches!(opt.def.target, larp_game::settings::Target::Field { .. }) || on_off(opt.def.choices).is_some() {
        return None;
    }
    let v = opt.title?;
    opt.def.choices.iter().position(|c| (c.value - v).abs() < 1e-6)
}

/// The values a row steps through (`None`: the default): a switch's off and
/// on, else the default and each choice (the default left out where it is
/// one of the choices).
fn opt_picks(s: &State, o: usize) -> Vec<Pick> {
    let def = s.opts[o].def;
    match on_off(def.choices) {
        Some((off, on)) => vec![Some(off), Some(on)],
        None if default_choice(def).is_some() || title_choice(s, o).is_some() => (0..def.choices.len()).map(Some).collect(),
        None => std::iter::once(None).chain((0..def.choices.len()).map(Some)).collect(),
    }
}

/// Where option `o` stands among `picks` ([`opt_picks`]): its default as
/// the choice it is.
fn opt_at(s: &State, o: usize, picks: &[Pick]) -> Option<usize> {
    let opt = &s.opts[o];
    // A number of the file's that is none of the choices stands at none.
    if opt.custom.is_some() {
        return None;
    }
    let at = opt.wanted.or_else(|| default_choice(opt.def)).or_else(|| title_choice(s, o));
    picks.iter().position(|&p| p == at)
}

/// A choice's text as Darner's F1 menu showed it, in capitals.
fn choice_shown(key: &str, text: &str) -> String {
    match (key, text) {
        // "AUTO" is the default's name; this one takes the monitor's shape.
        ("aspect_ratio", "auto") => "MATCH MONITOR".to_owned(),
        // The consoles that ray-trace neither run these at their lowest.
        ("rt_directional_shadows" | "rt_local_shadows", "low") => "OFF".to_owned(),
        ("upscaler_sharpening", "1") => "1.0".to_owned(),
        ("reflex", "boost") => "ON + BOOST".to_owned(),
        (_, "photo") => "PHOTO MODE ONLY".to_owned(),
        ("frame_rate", "unlocked") => "NONE".to_owned(),
        _ => text.to_ascii_uppercase(),
    }
}

/// The value the PS5 Pro runs an option at, for the options in which it
/// differs from the PS5 and Xbox Series X.
const PS5_PRO: &[(&str, &str)] = &[
    ("global_illumination_quality", "high"),
    ("directional_shadow_quality", "low"),
    ("local_shadow_quality", "low"),
    ("bvh_quality", "ultra"),
    ("rt_directional_shadows", "high"),
    ("rt_local_shadows", "high"),
    ("shadow_alpha_shadow_quality", "high"),
];

/// The same for the Xbox Series S.
const SERIES_S: &[(&str, &str)] = &[
    ("directional_shadow_quality", "medium"),
    ("local_shadow_quality", "low"),
    ("bvh_quality", "low"),
    ("shadow_alpha_shadow_quality", "low"),
    ("shadow_grass_shadows", "low"),
    ("texture_streaming_quality", "low"),
    ("manual_mip_bias", "-1.5"),
    ("tessellation", "low"),
    ("imposter_quality", "low"),
    ("decoration_resolution_shift", "1"),
    ("vehicle_max_texture_quality", "medium"),
    ("vehicle_hd_count", "0"),
    ("weapon_max_texture_quality", "low"),
    ("grass_lod", "0.8"),
    ("tree_quality", "low"),
    ("timecycle_quality", "low"),
    ("water_simulation_quality", "medium"),
    ("water_surface_wave_sim_quality", "medium"),
    ("water_tessellation_quality", "low"),
    ("volumetrics_lighting_quality", "low"),
    ("hair_gpu_memory_budget", "low"),
    ("hair_simulation_quality", "low"),
];

/// Whether a console runs a switch on: the PS5 and Xbox Series X, then the
/// Xbox Series S and the PS5 Pro, `None` where that is not known.
struct Switch {
    key: &'static str,
    x: bool,
    s: Option<bool>,
    pro: Option<bool>,
}

const fn sw(key: &'static str, x: bool, s: Option<bool>, pro: Option<bool>) -> Switch {
    Switch { key, x, s, pro }
}

/// The PS5 and Series X column is what the game itself applies as a Series X;
/// the others are from a table of each console's settings, which has only
/// some of these.
const SWITCHES: &[Switch] = &[
    sw("async_compute_enabled", true, None, None),
    sw("damage_models_enabled", true, None, None),
    sw("transfer_queues_enabled", true, None, None),
    sw("tree_tessellation_enabled", false, None, None),
    sw("volumetrics_raymarch_resolution_unclamped", false, None, None),
    sw("water_reflection_ssr", true, Some(true), Some(true)),
    sw("map_msaa", false, None, None),
    sw("vrs_enabled", false, None, None),
    sw("rt_dynamic_shadows", true, None, None),
    sw("shadow_alpha_tinted_shadows", true, Some(false), Some(true)),
    sw("shadow_long_shadows", false, None, None),
    sw("shadow_particle_shadows", true, Some(true), Some(true)),
    sw("rt_lod_light_shadows", false, Some(false), Some(true)),
];

fn switch_of(key: &str) -> Option<&'static Switch> {
    SWITCHES.iter().find(|w| w.key == key)
}

/// A switch's description's end: how each console has it.
fn consoles_said(key: &str) -> Option<String> {
    let w = switch_of(key)?;
    let said = |on: Option<bool>| match on {
        Some(true) => "ON",
        Some(false) => "OFF",
        None => "UNKNOWN",
    };
    Some(format!("PS5 / XBOX SERIES X: {}. XBOX SERIES S: {}. PS5 PRO: {}.", said(Some(w.x)), said(w.s), said(w.pro)))
}

/// Who runs the switch's side `on`, as it is written on that side; empty for
/// nobody known to.
fn side_mark(w: &Switch, on: bool) -> String {
    if w.x == on {
        return shared_mark(w.pro == Some(on), w.s == Some(on)).to_owned();
    }
    let mut who = Vec::new();
    if w.s == Some(on) {
        who.push("XBOX SERIES S");
    }
    if w.pro == Some(on) {
        who.push("PS5 PRO");
    }
    if who.is_empty() { String::new() } else { format!("({})", who.join(" / ")) }
}

/// The options the table of each console's settings has: one of these that
/// [`PS5_PRO`] or [`SERIES_S`] does not name runs the same there.
#[rustfmt::skip]
const TABLED: &[&str] = &[
    "global_illumination_quality", "lighting_quality", "reflection_quality", "mirror_quality",
    "directional_shadow_quality", "local_shadow_quality", "bvh_quality", "rt_directional_shadows",
    "rt_local_shadows", "shadow_alpha_shadow_quality", "shadow_grass_shadows", "shadow_soft_shadows",
    "texture_quality", "texture_streaming_quality", "manual_mip_bias", "tessellation", "pom_quality",
    "lod_scale", "imposter_quality", "decoration_resolution_shift", "vehicle_max_texture_quality",
    "vehicle_hd_count", "weapon_max_texture_quality", "grass_lod", "tree_quality", "timecycle_quality",
    "water_quality", "water_lighting_quality", "water_simulation_quality", "water_surface_wave_sim_quality",
    "water_tessellation_quality", "deepsurface_quality", "volumetrics_quality",
    "volumetrics_lighting_quality", "particle_quality", "hair_gpu_memory_budget",
    "hair_simulation_quality", "subsurface_scatter_quality",
];

/// Who runs a value the PS5 and Xbox Series X run: those two, with the PS5
/// Pro and the Series S where they are known to run it too.
fn shared_mark(pro: bool, series_s: bool) -> &'static str {
    match (pro, series_s) {
        (true, true) => "(PS5 / PS5 PRO / XBOX SERIES X / S)",
        (true, false) => "(PS5 / PS5 PRO / XBOX SERIES X)",
        (false, true) => "(PS5 / XBOX SERIES X / S)",
        (false, false) => "(PS5 / XBOX SERIES X)",
    }
}

/// [`shared_mark`] for the value of option `key` the game itself has.
fn console_mark(key: &str) -> &'static str {
    let tabled = TABLED.contains(&key);
    let same = |console: &[(&str, &str)]| tabled && !console.iter().any(|(k, _)| *k == key);
    shared_mark(same(PS5_PRO), same(SERIES_S))
}

/// The choice of option `o` that `console` ([`PS5_PRO`] or [`SERIES_S`])
/// runs it at, if that differs from the PS5 and Xbox Series X.
fn console_choice(s: &State, o: usize, console: &[(&str, &str)]) -> Option<usize> {
    let def = s.opts[o].def;
    let (_, text) = console.iter().find(|(key, _)| *key == def.key)?;
    def.choices.iter().position(|c| c.text.eq_ignore_ascii_case(text))
}

/// Option `o`'s value `pick` as the row shows it: a choice as Darner's, the
/// layer's default as what it is, the title's own value as "(THE GAME)".
fn opt_shown(s: &State, o: usize, pick: Pick) -> String {
    let opt = &s.opts[o];
    let key = opt.def.key;
    let mark = |i: usize, text: String| match () {
        () if title_choice(s, o) == Some(i) => format!("{text} {}", console_mark(key)),
        () => {
            let mut who = Vec::new();
            if console_choice(s, o, SERIES_S) == Some(i) {
                who.push("XBOX SERIES S");
            }
            if console_choice(s, o, PS5_PRO) == Some(i) {
                who.push("PS5 PRO");
            }
            if who.is_empty() { text } else { format!("{text} ({})", who.join(" / ")) }
        }
    };
    match pick {
        Some(i) => mark(i, choice_shown(key, opt.def.choices[i].text)),
        None if let Some(i) = title_choice(s, o).filter(|_| opt.custom.is_none()) => mark(i, choice_shown(key, opt.def.choices[i].text)),
        None if let Some(v) = opt.custom => opt.number(v).to_ascii_uppercase(),
        None if let Some(i) = default_choice(opt.def) => choice_shown(key, opt.def.choices[i].text),
        None if key == "aspect_ratio" => "AUTO".to_owned(),
        None if let Some(ours) = opt.def.target.layer_default() => {
            if ours.contains("where the card has it") { "AUTO (DLSS, ELSE FSR)".to_owned() } else { ours.to_ascii_uppercase() }
        }
        None => match opt.title {
            Some(v) => {
                // The levels the game has beyond the ones to pick.
                let quality = opt.def.choices.iter().any(|c| c.text == "ultra");
                let name = match v {
                    v if quality && v == 4.0 => "CUSTOM".to_owned(),
                    v if quality && v == 5.0 => "SPECIAL".to_owned(),
                    v => choice_shown(key, &opt.number(v)),
                };
                format!("{name} {}", console_mark(key))
            }
            None => "THE GAME'S".to_owned(),
        },
    }
}

/// Whether an on/off option is on now (its default the layer's own).
fn opt_on(s: &State, o: usize) -> bool {
    let opt = &s.opts[o];
    if let Some((_, v)) = &opt.env {
        return *v != 0.0;
    }
    match opt.wanted {
        Some(i) => opt.def.choices[i].value != 0.0,
        None => match opt.def.target.layer_default() {
            Some(t) => t == "on",
            // The title's own value of a field of its settings.
            None => opt.title.is_some_and(|v| v != 0.0),
        },
    }
}

/// Changes row `i` by `step` through its values, written at once.
fn change(s: &mut State, i: usize, step: isize) {
    let item = &items()[i];
    if item.key == KEY_BINDINGS {
        binds::open(s);
        return;
    }
    if let Some(kind) = Kind::of(item.key) {
        s.menu.note = install::press(kind).unwrap_or_default();
        return;
    }
    let Some(o) = opt_of(s, item.key) else { return };
    if let (Some(var), Some(_)) = (s.opts[o].def.env, &s.opts[o].env) {
        s.menu.note = format!("FIXED BY {var} IN THE ENVIRONMENT: NOT CHANGED HERE");
        return;
    }
    let picks = opt_picks(s, o);
    let at = match on_off(s.opts[o].def.choices) {
        Some((off, on)) => Some(picks.iter().position(|&p| p == Some(if opt_on(s, o) { on } else { off })).unwrap_or(0)),
        None => match s.menu.staged.filter(|_| item.key == STAGED) {
            Some(staged) => picks.iter().position(|&p| p == staged),
            None => opt_at(s, o, &picks),
        },
    };
    let next = match at {
        Some(at) => (at as isize + step).rem_euclid(picks.len() as isize) as usize,
        None if step > 0 => 0,
        None => picks.len() - 1,
    };
    if item.key == STAGED {
        // Only picked here: [`apply`] switches to it.
        s.menu.staged = (opt_at(s, o, &picks) != Some(next)).then_some(picks[next]);
        s.menu.note = if s.menu.staged.is_some() { "CLICK APPLY (OR PRESS ENTER) TO SWITCH".to_owned() } else { String::new() };
        return;
    }
    let mut saved = set_opt(s, o, picks[next]);
    if let Some(with) = (item.key == "heat_haze").then(|| opt_of(s, "haze_scatter")).flatten()
        && s.opts[with].env.is_none()
    {
        saved = saved.and(set_opt(s, with, picks[next]));
    }
    let live = matches!(s.opts[o].when(s.live), When::Now | When::Reset);
    s.menu.note = saved_note(saved, live);
}

/// The row whose pick waits for its Apply button.
const STAGED: &str = "upscaler";

/// Switches to the upscaler picked.
fn apply(s: &mut State) {
    let Some(o) = opt_of(s, STAGED) else { return };
    let Some(to) = s.menu.staged.take() else {
        s.menu.note = "NOTHING NEW TO APPLY".to_owned();
        return;
    };
    let saved = set_opt(s, o, to);
    let live = matches!(s.opts[o].when(s.live), When::Now | When::Reset);
    s.menu.note = saved_note(saved, live);
}

fn saved_note(saved: Result<(), String>, live: bool) -> String {
    match (saved, live) {
        (Ok(()), true) => "SAVED. ON NOW".to_owned(),
        (Ok(()), false) => "SAVED. APPLIES AT THE NEXT START".to_owned(),
        (Err(_), _) => "COULD NOT SAVE THE SETTINGS FILE".to_owned(),
    }
}

/// The file's value of option `o` becomes `to`: written to the file at
/// once, and given to the title at once or at the next start.
fn set_opt(s: &mut State, o: usize, to: Pick) -> Result<(), String> {
    // The title's own choice is the default: nothing is written for it.
    let to = if to.is_some() && to == title_choice(s, o) { None } else { to };
    let opt = &mut s.opts[o];
    if opt.wanted == to && opt.custom.is_none() {
        return Ok(());
    }
    let (was, def) = (opt.text(opt.wanted), opt.def);
    opt.wanted = to;
    // A choice of the menu's in place of a number of the file's.
    opt.custom = None;
    let text = to.map_or("default", |i| def.choices[i].text);
    s.file.set(def.key, text, def.page);
    let saved = save(&s.path, &s.file.text());
    let said = match &saved {
        Ok(()) => format!("written to {}", s.path.display()),
        Err(e) => format!("not written to {} ({e})", s.path.display()),
    };
    let opt = &mut s.opts[o];
    let when = match opt.when(s.live) {
        w @ (When::Now | When::Reset) if !def.target.in_block() => {
            opt.running = to;
            super::ours(def.target, to.map(|i| def.choices[i].value));
            if w == When::Now { "at once, by the layer" } else { "at the title's frame reset, which the layer asks for" }
                .to_owned()
        }
        w @ (When::Now | When::Reset) => {
            opt.queued = Some(to);
            QUEUED.store(true, Ordering::Release);
            if w == When::Now { "at once" } else { "at once, by the title's frame reset" }.to_owned()
        }
        When::Start(why) | When::NextStart(why) => format!("at the next start ({why})"),
    };
    println!("settings       menu: {} {} -> {}, {when}; {said}", def.key, was, opt.text(to));
    // Again with the time, in the same log as what the card is given to run.
    tracing::info!("settings changed in the menu: {} {} -> {}", def.key, was, opt.text(to));
    saved.map_err(|e| e.to_string())
}

// --- The buttons ---

fn run(s: &mut State, action: Action, armed: Option<Action>) {
    if let Some(ask) = confirm_text(action)
        && armed != Some(action)
    {
        s.menu.armed = Some(action);
        s.menu.note = ask.to_owned();
        return;
    }
    s.menu.note.clear();
    match action {
        Action::Save => {
            s.menu.note = match save(&s.path, &s.file.text()) {
                Ok(()) => "SAVED. APPLIES AT THE NEXT START".to_owned(),
                Err(_) => "COULD NOT SAVE THE SETTINGS FILE".to_owned(),
            };
        }
        Action::SaveQuit => {
            let _ = save(&s.path, &s.file.text());
            println!("settings       menu: saved, closing the game");
            crate::modules::lifecycle::end_title("settings menu: save and quit", Box::new(|| {}));
            close(s);
        }
        Action::Reset => reset(s),
        Action::Close => close(s),
        Action::SaveRestart => {
            let _ = save(&s.path, &s.file.text());
            match start_again() {
                Ok(()) => {
                    println!("settings       menu: saved, restarting the game");
                    crate::modules::lifecycle::end_title("settings menu: save and restart", Box::new(|| {}));
                    close(s);
                }
                Err(e) => {
                    tracing::warn!("settings: the game not started again ({e})");
                    s.menu.note = "SAVED. COULD NOT RESTART THE GAME".to_owned();
                }
            }
        }
    }
}

/// Every row of every page back to its default.
fn reset(s: &mut State) {
    s.menu.staged = None;
    let mut failed = false;
    for o in 0..s.opts.len() {
        if s.opts[o].env.is_none() && !s.opts[o].def.at_launch() {
            failed |= set_opt(s, o, None).is_err();
        }
    }
    println!("settings       menu: every option back to its default");
    s.menu.note = if failed {
        "COULD NOT SAVE THE SETTINGS FILE".to_owned()
    } else {
        "RESET. EVERY SETTING AT ITS DEFAULT; SOME APPLY AT THE NEXT START".to_owned()
    };
}

// --- The box ---

/// How the box closes, by what drives it.
fn hint(s: &State) -> &'static str {
    if s.menu.pad { "F1/ESC OR B/CIRCLE CLOSES" } else { "F1 OR ESC CLOSES" }
}

/// The colour of a value: on, off, the picture's main choices, the rest.
fn value_colour(key: &str, shown: &str) -> Rgb {
    let first = shown.split([' ', '(']).next().unwrap_or("");
    match first {
        "ON" | "2X" | "3X" | "4X" | "BOOST" => theme::MINT,
        "OFF" | "NONE" => theme::MUTED,
        _ if matches!(key, "upscaler" | "upscaler_mode" | "frame_generator") => theme::CYAN,
        _ => theme::TEXT,
    }
}

/// Row `i` as it is drawn.
fn row_of(s: &State, i: usize) -> Row {
    let item = &items()[i];
    let label = item.label.clone();
    if item.key == WARNING {
        return Row::Warning { text: WARNING_TEXT.to_owned() };
    }
    if item.key == KEY_BINDINGS {
        return Row::Setting {
            label,
            value: "ENTER".to_owned(),
            detail: Some(crate::modules::gameinput::mnk::bindings_path().display().to_string().to_ascii_uppercase()),
            colour: theme::CYAN,
            changed: false,
            live: true,
            toggle: None,
            place: None,
            gap: item.gap,
            marks: None,
            locked: false,
        };
    }
    if let Some(kind) = Kind::of(item.key) {
        let locked = kind == Kind::Dlss && !install::reshade_installed();
        let (value, detail, colour) = match (install::running(), kind) {
            (Some(now), _) if now == kind => ("INSTALLING...", None, theme::AMBER),
            _ if locked => ("LOCKED", Some("INSTALL RESHADE FIRST".to_owned()), theme::MUTED),
            (_, Kind::ReShade) if install::reshade_installed() => ("INSTALLED", Some("ENTER INSTALLS IT AGAIN".to_owned()), theme::MINT),
            (_, Kind::Dlss) if install::dlss_installed() => ("INSTALLED", Some("ENTER INSTALLS IT AGAIN".to_owned()), theme::MINT),
            (_, Kind::Dlss) => ("ENTER", Some("NEEDS THE FILES IN BIN\\DLSS-5-FILES".to_owned()), theme::CYAN),
            _ => ("ENTER", None, theme::CYAN),
        };
        return Row::Setting {
            label,
            value: value.to_owned(),
            detail,
            colour,
            changed: false,
            live: true,
            toggle: None,
            place: None,
            gap: item.gap,
            marks: None,
            locked,
        };
    }
    let Some(o) = opt_of(s, item.key) else {
        return Row::Line { text: label, colour: theme::MUTED, strong: false, action: false };
    };
    let opt = &s.opts[o];
    let live = matches!(opt.when(s.live), When::Now | When::Reset);
    let mut detail = None;
    let toggle = on_off(opt.def.choices).map(|_| opt_on(s, o));
    let value = match (&opt.env, toggle) {
        (Some((text, _)), _) => {
            detail = opt.def.env.map(|var| format!("FIXED BY {var}={} IN THE ENVIRONMENT", text.to_ascii_uppercase()));
            text.to_ascii_uppercase()
        }
        (None, Some(on)) => (if on { "ON" } else { "OFF" }).to_owned(),
        (None, None) => opt_shown(s, o, s.menu.staged.filter(|_| item.key == STAGED).unwrap_or(opt.wanted)),
    };
    if item.key == STAGED && s.menu.staged.is_some() {
        detail = Some("NOT APPLIED YET".to_owned());
    }
    if detail.is_none() {
        let status = if !live && opt.wanted != opt.running {
            format!("THIS RUN: {}", opt_shown(s, o, opt.running))
        } else if s.manager.is_none() && opt.def.target.in_block() {
            "NO HOOKS FOR THIS BUILD: THE GAME'S SETTINGS ARE NOT CHANGED".to_owned()
        } else {
            super::ours_status(opt.def.target).to_ascii_uppercase()
        };
        detail = (!status.is_empty()).then_some(status);
    }
    let colour = if opt.env.is_some() { theme::AMBER } else { value_colour(item.key, &value) };
    let place = match toggle {
        Some(_) => None,
        None => {
            let picks = opt_picks(s, o);
            let at = match s.menu.staged.filter(|_| item.key == STAGED) {
                Some(staged) => picks.iter().position(|&p| p == staged),
                None => opt_at(s, o, &picks),
            };
            at.map(|at| (at + 1, picks.len()))
        }
    };
    // A switch says on its sides which consoles run it so.
    let marks = toggle.and(switch_of(item.key)).map(|w| (side_mark(w, false), side_mark(w, true)));
    Row::Setting { label, value, detail, colour, changed: !live && opt.wanted != opt.running, live, toggle, place, gap: item.gap, marks, locked: false }
}

/// What row `i` does, and why a change of it waits for the next start (the
/// box says when it applies).
fn about_of(s: &State, i: usize) -> String {
    let item = &items()[i];
    let about = match consoles_said(item.key) {
        Some(said) => format!("{} {said}", item.about),
        None => item.about.clone(),
    };
    // HDR OUTPUT's and HEAT HAZE's descriptions end where they are written to.
    match opt_of(s, item.key).filter(|_| !matches!(item.key, "hdr" | "heat_haze")).map(|o| s.opts[o].when(s.live)) {
        Some(When::Start(why) | When::NextStart(why)) => format!("{about} NEXT START: {}.", darner_style(why)),
        _ => about,
    }
}

/// The box for the menu as it stands, shown from the next present.
fn show(s: &State) {
    if let Some(page) = &s.menu.bind {
        f1::show(binds::view(s, page));
        return;
    }
    let tab = s.menu.tab;
    let list = page_items(tab);
    let (top, shift) = drawn_top(s, list.len());
    let shown = shown_lines(s);
    let rows: Vec<Row> = shown
        .iter()
        .map(|line| match *line {
            Line::Item(i) => row_of(s, i),
            Line::Action(a) => Row::Line { text: ACTIONS[a].1.to_owned(), colour: ACTIONS[a].3, strong: true, action: true },
            Line::Tabs => unreachable!("the tabs are not a row"),
        })
        .collect();
    let picked = shown.iter().position(|l| *l == s.menu.at);
    let apply = shown
        .iter()
        .position(|line| matches!(*line, Line::Item(i) if items()[i].key == STAGED))
        .map(|row| (row, s.menu.hover_apply));
    let about = match s.menu.at {
        Line::Tabs => {
            "WHICH ROWS ARE SHOWN: LEFT AND RIGHT TURN THE PAGE. DISPLAY, CONTROLS, GRAPHICS SETTINGS, ADVANCED GRAPHICS SETTINGS AND POST-FX."
                .to_owned()
        }
        Line::Item(i) => about_of(s, i),
        Line::Action(a) => ACTIONS[a].2.to_owned(),
    };
    let help = if s.menu.pad {
        "D-PAD/ARROWS PICK OR CHANGE   A/CROSS OR ENTER SELECTS"
    } else {
        "UP/DOWN PICK  LEFT/RIGHT CHANGE  ENTER DOES IT"
    };
    let note = if let Some(installing) = install::status_note() {
        installing
    } else if !s.menu.note.is_empty() {
        s.menu.note.clone()
    } else if s.manager.is_none() {
        "NO HOOKS FOR THIS BUILD: ONLY THE LAYER'S OWN OPTIONS APPLY".to_owned()
    } else {
        "* = CHANGED: APPLIES AT THE NEXT START UNLESS LIVE".to_owned()
    };
    f1::show(View {
        title: TITLE.to_owned(),
        hint: hint(s).to_owned(),
        help: help.to_owned(),
        lead: list.is_empty().then(|| "NOTHING ON THIS PAGE".to_owned()),
        rows,
        picked,
        about,
        notice: match s.menu.at {
            Line::Item(i) if items()[i].tab == Tab::Effects => POSTFX_NOTICE.to_owned(),
            _ => String::new(),
        },
        note,
        tabs: Some((TABS.iter().map(|(_, name)| (*name).to_owned()).collect(), tab, s.menu.at == Line::Tabs)),
        scroll: (top as f32, list.len(), max_top(&list)),
        shift,
        build: larp_gpu::overlay::BUILD.to_owned(),
        link: String::new(),
        hover_tab: s.menu.hover_tab,
        pressed: s.menu.press.filter(|held| held.tab == tab).map(|held| held.hit),
        apply,
    });
}

/// How many of the page's rows from `top` fit the list's height, the spaces
/// above the rows that start a group counted.
fn visible(list: &[usize], top: usize) -> usize {
    let room = f1::ROWS as f32 * f1::ROW_H;
    let (mut used, mut n) = (0.0, 0);
    for &i in list.iter().skip(top) {
        let h = f1::ROW_H + if items()[i].gap { f1::GAP } else { 0.0 };
        if used + h > room + 0.01 {
            break;
        }
        used += h;
        n += 1;
    }
    n.max(1)
}

/// The least first row at which the list reaches its last row.
fn max_top(list: &[usize]) -> usize {
    (0..list.len()).find(|&t| t + visible(list, t) >= list.len()).unwrap_or(0)
}

/// The first row drawn and how far it is shifted up (0 to under 1 row).
fn drawn_top(s: &State, _total: usize) -> (usize, f32) {
    let last = max_top(&page_items(s.menu.tab));
    let pos = s.menu.pos.clamp(0.0, last as f32);
    let base = (pos.floor() as usize).min(last);
    let frac = if base >= last { 0.0 } else { pos - base as f32 };
    (base, if frac < 0.001 { 0.0 } else { frac })
}

/// Rows a poll moves the list's drawn place toward its place, by a third of
/// what is left, so that a scroll glides; true while it moves.
fn ease(s: &mut State) -> bool {
    let (tab, top) = (s.menu.tab, s.menu.top as f32);
    if s.menu.pos_tab != tab {
        s.menu.pos_tab = tab;
        s.menu.pos = top;
        return true;
    }
    let left = top - s.menu.pos;
    if left.abs() < 0.001 {
        s.menu.eased = None;
        return false;
    }
    s.menu.pos = if left.abs() < 0.03 { top } else { s.menu.pos + left * 0.3 };
    true
}

/// The settings' lines shown, in the order of the view's rows ([`show`]):
/// the page's rows in the list's window, then the buttons.
fn shown_lines(s: &State) -> Vec<Line> {
    let list = page_items(s.menu.tab);
    let (base, frac) = drawn_top(s, list.len());
    // One more row shows while the list is between two places.
    let rows = visible(&list, base) + 1 + usize::from(frac > 0.0);
    list[base..(base + rows).min(list.len())]
        .iter()
        .map(|&i| Line::Item(i))
        .chain((0..ACTIONS.len()).map(Line::Action))
        .collect()
}

// --- The mouse (ported from Darner's) ---

/// Whether the menu is open, for the window's procedure, which does not
/// take the settings' lock (the poll's thread holds it while it may wait
/// on the window).
static OPEN: AtomicBool = AtomicBool::new(false);

/// The pointer over the box: 0 the arrow, 1 and 2 the two diagonals a corner
/// is resized along.
static CURSOR: AtomicI32 = AtomicI32::new(0);

/// A mouse button the window's procedure saw go down or up while the menu
/// is open, and where the mouse was then (`larp_gpu::overlay::cursor_client`).
#[derive(Clone, Copy, Debug)]
struct Click {
    right: bool,
    down: bool,
    at: Option<(i32, i32, i32, i32)>,
}

static CLICKS: Mutex<Vec<Click>> = Mutex::new(Vec::new());
/// The wheel's turn while the menu is open (120 a notch), not yet scrolled.
static WHEEL: AtomicI32 = AtomicI32::new(0);

/// A message of the title's window, before the mouse and keyboard's and the
/// title's own handling. While the menu is open: the pointer is the
/// system's arrow, shown whatever hid it, and the mouse's buttons and wheel
/// are the menu's; `Some` is the answer then, and the title does not see
/// the message.
pub fn window_message(message: u32, wparam: usize, lparam: isize) -> Option<isize> {
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    let open = OPEN.load(Ordering::Acquire);
    show_pointer(open);
    if !open {
        return None;
    }
    let button = |right: bool, down: bool| {
        let at = larp_gpu::overlay::cursor_client();
        CLICKS.lock().unwrap_or_else(|e| e.into_inner()).push(Click { right, down, at });
    };
    match message {
        wm::WM_SETCURSOR if (lparam & 0xFFFF) as u32 == wm::HTCLIENT => {
            let shape = match CURSOR.load(Ordering::Relaxed) {
                1 => wm::IDC_SIZENWSE,
                2 => wm::IDC_SIZENESW,
                _ => wm::IDC_ARROW,
            };
            // SAFETY: plain calls on the window's own thread; a system pointer.
            unsafe { wm::SetCursor(wm::LoadCursorW(std::ptr::null_mut(), shape)) };
            Some(1)
        }
        wm::WM_LBUTTONDOWN | wm::WM_LBUTTONDBLCLK => {
            button(false, true);
            Some(0)
        }
        wm::WM_LBUTTONUP => {
            button(false, false);
            Some(0)
        }
        wm::WM_RBUTTONDOWN | wm::WM_RBUTTONDBLCLK => {
            button(true, true);
            Some(0)
        }
        wm::WM_RBUTTONUP => {
            button(true, false);
            Some(0)
        }
        wm::WM_MBUTTONDOWN | wm::WM_MBUTTONUP | wm::WM_MBUTTONDBLCLK | wm::WM_MOUSEHWHEEL => Some(0),
        wm::WM_XBUTTONDOWN | wm::WM_XBUTTONUP | wm::WM_XBUTTONDBLCLK => Some(1),
        wm::WM_MOUSEWHEEL => {
            WHEEL.fetch_add(i32::from((wparam >> 16) as u16 as i16), Ordering::Relaxed);
            Some(0)
        }
        _ => None,
    }
}

thread_local! {
    /// How many times this thread raised the pointer's display count to show
    /// it while the menu is open; `None` while it is not raised.
    static RAISED: Cell<Option<i32>> = const { Cell::new(None) };
}

/// On the window's thread: the pointer's display count raised until it
/// shows while the menu is open (a pad's play may have it hidden), put back
/// as it was once it closes.
fn show_pointer(open: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::ShowCursor;
    RAISED.with(|raised| match (open, raised.get()) {
        (true, None) => {
            let mut times = 0;
            // SAFETY: plain calls; each is counted and taken back at the close.
            unsafe {
                loop {
                    let count = ShowCursor(1);
                    times += 1;
                    if count >= 0 || times >= 64 {
                        // Shown already before: nothing to raise.
                        if times == 1 && count > 0 {
                            ShowCursor(0);
                            times = 0;
                        }
                        break;
                    }
                }
            }
            raised.set(Some(times));
        }
        (false, Some(times)) => {
            for _ in 0..times {
                // SAFETY: a plain call, taking back one of ours.
                unsafe { ShowCursor(0) };
            }
            raised.set(None);
        }
        _ => {}
    });
}

/// Has the window set its pointer again (the arrow while the menu is open;
/// what it was, or hidden while the mouse is held, after).
fn refresh_cursor() {
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    let hwnd = larp_gpu::overlay::window();
    if hwnd != 0 {
        // SAFETY: a posted message to a window of this process.
        unsafe {
            wm::PostMessageW(hwnd as _, wm::WM_SETCURSOR, hwnd, (wm::HTCLIENT as isize) | ((wm::WM_MOUSEMOVE as isize) << 16));
        }
    }
}

/// The wheel's whole notches since the last call, the rest kept (positive:
/// away from the player, up the list).
fn wheel_notches() -> i32 {
    const NOTCH: i32 = 120;
    let mut now = WHEEL.load(Ordering::Relaxed);
    loop {
        let notches = now / NOTCH;
        if notches == 0 {
            return 0;
        }
        match WHEEL.compare_exchange_weak(now, now % NOTCH, Ordering::Relaxed, Ordering::Relaxed) {
            Ok(_) => return notches,
            Err(actual) => now = actual,
        }
    }
}

/// The lines one wheel notch scrolls, as the system's mouse setting has it
/// (3 by default; a page where it says a page at a time, `shown`).
fn wheel_lines(shown: usize) -> usize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SPI_GETWHEELSCROLLLINES, SystemParametersInfoW};
    const WHEEL_PAGESCROLL: u32 = u32::MAX;
    let mut lines: u32 = 3;
    // SAFETY: SPI_GETWHEELSCROLLLINES writes one UINT to the pointer given.
    let ok = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut lines).cast(), 0) };
    if ok != 0 {
        return if lines == WHEEL_PAGESCROLL { shown.max(1) } else { (lines as usize).max(1) };
    }
    3
}

/// The mouse's share of a poll while the menu is open: the row under it
/// picked as it moves, the clicks since the last poll, the wheel. True if
/// the box is to be drawn again.
fn mouse(s: &mut State) -> bool {
    let cursor = larp_gpu::overlay::cursor_client();
    let mut redraw = hover(s, cursor);
    let clicks = std::mem::take(&mut *CLICKS.lock().unwrap_or_else(|e| e.into_inner()));
    for click in clicks {
        if !s.menu.open {
            break;
        }
        if click.right {
            // A right click in the window closes (the bindings: goes back).
            if !click.down && click.at.is_some() {
                if s.menu.bind.is_some() {
                    binds::act(s, BACK);
                } else {
                    close(s);
                }
                redraw = true;
            }
        } else if click.down {
            // The scroll bar's thumb or track: held, the list follows the mouse.
            if let Some(f1::Hit::Bar { at }) = click.at.and_then(f1::hit) {
                s.menu.drag = true;
                redraw |= drag_to(s, at as f32 / 1000.0);
                continue;
            }
            // A corner: held, the box is sized with the mouse.
            if click.at.is_some_and(f1::grab_corner) {
                s.menu.sizing = true;
                continue;
            }
            // The performance panel's corners, then the rest of it.
            if click.at.is_some_and(|at| f1::hit(at).is_none() && perf::grab_corner(at)) {
                s.menu.sizing_stats = true;
                continue;
            }
            // The performance panel, where the box is not over it.
            if click.at.is_some_and(|at| f1::hit(at).is_none() && perf::grab(at)) {
                s.menu.moving_stats = true;
                continue;
            }
            // A place with nothing to click: held, the box follows the mouse.
            if click.at.is_some_and(f1::grab) {
                s.menu.moving = true;
                continue;
            }
            // Kept until the button goes up: dragging off cancels the click.
            s.menu.press = target(s, click.at);
            redraw |= s.menu.press.is_some();
        } else if std::mem::take(&mut s.menu.drag)
            | std::mem::take(&mut s.menu.moving)
            | std::mem::take(&mut s.menu.sizing)
            | std::mem::take(&mut s.menu.moving_stats)
            | std::mem::take(&mut s.menu.sizing_stats)
        {
            // The thumb, the box, its corner or the panel is let go.
            f1::release_corner();
            perf::release_corner();
        } else if let Some(held) = s.menu.press.take() {
            redraw = true;
            if target(s, click.at) == Some(held) {
                left_click(s, held.hit);
            }
        }
    }
    if s.menu.drag {
        // The mouse button is still held: the list follows the mouse up and down the track.
        if let Some(at) = cursor.and_then(f1::bar_at) {
            redraw |= drag_to(s, at);
        }
    }
    if s.menu.moving {
        // Let go outside the window, the button's release is not heard.
        if !left_held() {
            s.menu.moving = false;
        } else if let Some(at) = cursor {
            f1::drag(at);
        }
    }
    if s.menu.sizing {
        if !left_held() {
            s.menu.sizing = false;
            f1::release_corner();
        } else if let Some(at) = cursor {
            redraw |= f1::resize(at);
        }
    }
    if s.menu.moving_stats {
        if !left_held() {
            s.menu.moving_stats = false;
        } else if let Some(at) = cursor {
            perf::drag(at);
        }
    }
    if s.menu.sizing_stats {
        if !left_held() {
            s.menu.sizing_stats = false;
            perf::release_corner();
        } else if let Some(at) = cursor {
            perf::resize(at);
        }
    }
    let notches = wheel_notches();
    if notches != 0 && s.menu.open {
        redraw |= scroll(s, notches, cursor);
    }
    redraw
}

/// Whether the button that clicks is down (the right one, where the system
/// has the buttons swapped).
fn left_held() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    // SAFETY: plain queries of the system's settings and the mouse.
    unsafe {
        let key = if GetSystemMetrics(SM_SWAPBUTTON) != 0 { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(i32::from(key)) < 0
    }
}

/// The list's top row for the scroll bar's thumb held at `at` (0 to 1 down
/// the track), its middle there; true if that moved the list.
fn drag_to(s: &mut State, at: f32) -> bool {
    if s.menu.bind.is_some() {
        return binds::drag_to(s, at);
    }
    let list = page_items(s.menu.tab);
    let last = max_top(&list);
    let part = f1::thumb(list.len(), last);
    let first = ((at - part / 2.0) / (1.0 - part).max(0.01) * last as f32).round().clamp(0.0, last as f32) as usize;
    if first == s.menu.top {
        return false;
    }
    s.menu.top = first;
    // The line picked stays in the rows shown.
    if let Line::Item(i) = s.menu.at {
        let list = page_items(s.menu.tab);
        if let Some(place) = list.iter().position(|&r| r == i) {
            let kept = place.clamp(first, (first + visible(&list, first)).min(list.len()).saturating_sub(1).max(first));
            if items()[list[kept]].key != WARNING {
                s.menu.at = Line::Item(list[kept]);
            }
        }
    }
    true
}

/// What the mouse at `at` is on, on the page shown.
fn target(s: &State, at: Option<(i32, i32, i32, i32)>) -> Option<Press> {
    let hit = f1::hit(at?)?;
    Some(Press { tab: s.menu.tab, hit })
}

/// The tab under the mouse lit; the row under it picked when it has moved.
fn hover(s: &mut State, cursor: Option<(i32, i32, i32, i32)>) -> bool {
    let hit = cursor.and_then(f1::hit);
    let lit = match hit {
        Some(f1::Hit::Tab { place, .. }) => Some(place),
        _ => None,
    };
    let mut redraw = std::mem::replace(&mut s.menu.hover_tab, lit) != lit;
    let on_apply = hit == Some(f1::Hit::Apply);
    redraw |= std::mem::replace(&mut s.menu.hover_apply, on_apply) != on_apply;
    // The pointer says a corner can be pulled (kept while one is held).
    if !s.menu.sizing {
        let shape = match hit {
            Some(f1::Hit::Corner { right, bottom }) => 1 + i32::from(right != bottom),
            _ => 0,
        };
        if CURSOR.swap(shape, Ordering::Relaxed) != shape {
            refresh_cursor();
        }
    }
    let Some((x, y, ..)) = cursor else {
        s.menu.last_cursor = None;
        return redraw;
    };
    if s.menu.last_cursor == Some((x, y)) {
        return redraw;
    }
    s.menu.last_cursor = Some((x, y));
    if let Some(hit) = hit
        && pick(s, hit)
    {
        // A second Enter or click is asked of the line it was asked for.
        if s.menu.armed.take().is_some() {
            s.menu.note.clear();
        }
        redraw = true;
    }
    redraw
}

/// Picks the line of `hit` on the page shown; true if another was picked.
fn pick(s: &mut State, hit: f1::Hit) -> bool {
    if s.menu.bind.is_some() {
        return binds::pick(s, hit);
    }
    let line = match hit {
        f1::Hit::Tab { .. } => Line::Tabs,
        f1::Hit::Bar { .. } | f1::Hit::Box | f1::Hit::Corner { .. } => return false,
        f1::Hit::Apply => match page_items(s.menu.tab).into_iter().find(|&i| items()[i].key == STAGED) {
            Some(i) => Line::Item(i),
            None => return false,
        },
        f1::Hit::Row { row, .. } => match shown_lines(s).get(row) {
            Some(&line) => line,
            None => return false,
        },
    };
    std::mem::replace(&mut s.menu.at, line) != line
}

/// A left click on `hit`: a tab turned to; a setting stepped on (back on
/// its left arrow); a button run, as Enter runs it.
fn left_click(s: &mut State, hit: f1::Hit) {
    if s.menu.bind.is_some() {
        binds::click(s, hit);
        return;
    }
    let armed = s.menu.armed.take();
    match hit {
        f1::Hit::Tab { to, .. } => {
            s.menu.tab = to % TABS.len();
            s.menu.at = Line::Tabs;
            s.menu.top = 0;
            s.menu.note.clear();
        }
        f1::Hit::Bar { .. } | f1::Hit::Box | f1::Hit::Corner { .. } => {}
        f1::Hit::Apply => apply(s),
        f1::Hit::Row { row, back } => {
            let Some(&line) = shown_lines(s).get(row) else { return };
            s.menu.at = line;
            match line {
                Line::Item(i) => change(s, i, if back { -1 } else { 1 }),
                Line::Action(a) => run(s, ACTIONS[a].0, armed),
                Line::Tabs => {}
            }
        }
    }
}

/// Scrolls the list by `notches` of the wheel (positive: up) as lists
/// scroll on the desktop, stopping at the ends. The line picked is the one
/// now under the mouse, else the one picked if it is still shown, else the
/// nearest one shown. A list that fits does not move.
fn scroll(s: &mut State, notches: i32, cursor: Option<(i32, i32, i32, i32)>) -> bool {
    if s.menu.bind.is_some() {
        return binds::scroll(s, notches);
    }
    let list = page_items(s.menu.tab);
    let step = wheel_lines(f1::ROWS).saturating_mul(notches.unsigned_abs() as usize);
    let last = max_top(&list);
    let top = s.menu.top.min(last);
    let moved = if notches > 0 { top.saturating_sub(step) } else { top.saturating_add(step).min(last) };
    if moved == top {
        return false;
    }
    s.menu.top = moved;
    if let Line::Item(i) = s.menu.at
        && let Some(at) = list.iter().position(|&r| r == i)
    {
        let kept = at.clamp(moved, (moved + visible(&list, moved)).min(list.len()).saturating_sub(1).max(moved));
        if items()[list[kept]].key != WARNING {
            s.menu.at = Line::Item(list[kept]);
        }
    }
    if let Some(hit) = cursor.and_then(f1::hit) {
        pick(s, hit);
    }
    if s.menu.armed.take().is_some() {
        s.menu.note.clear();
    }
    true
}

/// KEY BINDINGS: `bindings.ini` in Notepad (written with the defaults
/// first if there is none).
fn open_bindings() -> String {
    let path = match crate::modules::gameinput::mnk::bindings_written() {
        Ok(path) => path,
        Err(e) => {
            tracing::warn!("settings: bindings.ini not written ({e})");
            return "COULD NOT WRITE BINDINGS.INI".to_owned();
        }
    };
    match std::process::Command::new("notepad.exe").arg(&path).spawn() {
        Ok(_) => {
            println!("settings       menu: {} opened in Notepad", path.display());
            "OPENED IN NOTEPAD: SAVE IT, THEN START THE GAME AGAIN".to_owned()
        }
        Err(e) => {
            tracing::warn!("settings: Notepad not started for {} ({e})", path.display());
            "COULD NOT START NOTEPAD".to_owned()
        }
    }
}

/// Starts this program again as it was started (its arguments and
/// environment, in its folder). The new one waits for this one to end
/// (`LARP_RESTART_AFTER`, `apps/larp` main). Its log is
/// `logs\play-restart.log` where there is a `logs` folder.
fn start_again() -> std::io::Result<()> {
    use std::process::Stdio;
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.args(std::env::args_os().skip(1)).env("LARP_RESTART_AFTER", std::process::id().to_string());
    command.stdin(Stdio::null());
    let log = std::fs::File::create("logs/play-restart.log").ok();
    match log.and_then(|f| f.try_clone().ok().map(|g| (f, g))) {
        Some((out, err)) => command.stdout(out).stderr(err),
        None => command.stdout(Stdio::null()).stderr(Stdio::null()),
    };
    command.spawn().map(drop)
}

#[cfg(test)]
mod console_tests {
    use super::*;

    /// Every console value named is one of a setting's choices, and every
    /// switch named is a switch.
    #[test]
    fn console_values_are_choices() {
        let of = |key: &str| SETTINGS.iter().find(|s| s.key == key).unwrap_or_else(|| panic!("no setting {key}"));
        for &(key, text) in PS5_PRO.iter().chain(SERIES_S) {
            assert!(of(key).choices.iter().any(|c| c.text.eq_ignore_ascii_case(text)), "{key} has no {text}");
        }
        for key in TABLED {
            of(key);
        }
        // What another console runs differently is in the table.
        for (key, _) in PS5_PRO.iter().chain(SERIES_S) {
            assert!(TABLED.contains(key), "{key} not tabled");
        }
        for w in SWITCHES {
            assert!(on_off(of(w.key).choices).is_some(), "{} is not a switch", w.key);
        }
    }

    #[test]
    fn switch_sides_name_their_consoles() {
        let sides = |key| {
            let w = switch_of(key).unwrap();
            (side_mark(w, false), side_mark(w, true))
        };
        let said = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(sides("rt_lod_light_shadows"), said("(PS5 / XBOX SERIES X / S)", "(PS5 PRO)"));
        assert_eq!(sides("shadow_alpha_tinted_shadows"), said("(XBOX SERIES S)", "(PS5 / PS5 PRO / XBOX SERIES X)"));
        assert_eq!(sides("shadow_particle_shadows"), said("", "(PS5 / PS5 PRO / XBOX SERIES X / S)"));
        assert_eq!(sides("map_msaa"), said("(PS5 / XBOX SERIES X)", ""));
        assert_eq!(console_mark("water_quality"), "(PS5 / PS5 PRO / XBOX SERIES X / S)");
        assert_eq!(console_mark("tree_quality"), "(PS5 / PS5 PRO / XBOX SERIES X)");
        assert_eq!(console_mark("global_illumination_quality"), "(PS5 / XBOX SERIES X / S)");
        assert_eq!(console_mark("bvh_quality"), "(PS5 / XBOX SERIES X)");
        assert_eq!(console_mark("decal_quality"), "(PS5 / XBOX SERIES X)");
    }
}
