//! The title's graphics settings the layer offers the player (the
//! settings file and the menu over the game, `larp_hle::settings`):
//! where each lies in the title's settings block, its type, the values
//! offered, and when a change reaches the picture.
//!
//! The block (0x6F8 bytes) is the one `frame_settings_mgr_apply` takes
//! and makes current: a profile part at +0x10 and the system part at
//! +0x450, whose graphics part is at +0x460, its advanced graphics part
//! at +0x4E0 and its video part at +0x628. Offsets here are of the
//! block, as read in the title's code.

/// The size of a settings block.
pub const BLOCK_SIZE: usize = 0x6F8;

/// How a field is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// One byte, 0 or 1.
    Bool,
    U32,
    I32,
    F32,
}

/// What an option sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A field of the title's settings block, at this offset.
    Field { at: usize, kind: Kind },
    /// The render size while an upscaler of ours answers the title's, as
    /// a part of the output size (`apps/larp` `fsr_render_size`).
    UpscalerScale,
    /// The driver's low latency mode (`larp_gpu::reflex`): 0 off, 1 on,
    /// 2 on with boost.
    Reflex,
    /// What answers the title's upscaler (`larp_gpu::dlss`): 0 the
    /// title's own, 1 DLSS, 2 FSR.
    Upscaler,
    /// The upscaled picture's sharpening (`larp_gpu::sharpen`): 0 off
    /// to 1.
    Sharpening,
    /// The colour lookup table on the finished picture (`larp_gpu::lut`):
    /// 0 off, else the table's place among those found, from 1.
    Lut,
    /// Live exposure brightness offset in EV (`larp_gpu::planes`): -2.0 to +2.0.
    Exposure,
    HudPlacement,
    HudScale,
    /// The percent of the title's own field of view (`larp_hle::firstperson`), from
    /// worldsmith by worldsmithh: 2 to 300.
    FieldOfView,
    /// The pictures frame generation makes to each of the title's frames
    /// (`larp_gpu::dlssfg`): 0 none, 1 to 3.
    FrameGeneration,
    /// What generates them (`larp_gpu::dlssfg`): 1 DLSS, 2 FSR.
    FrameGenerator,
    /// The levels below the title's choice every streamed texture is asked
    /// for (`larp_gpu::cardmem` `ask_texture_drop`): 0 to 2.
    TextureDetail,
    /// Opt-in NVAPI CPU-Visible VRAM (CVV) for NVIDIA GPUs with Resizable BAR /
    /// expanded BAR1 (> 256 MiB) when D3D12 `GPU_UPLOAD` is unavailable: 0 off, 1 on.
    NvapiCvv,
    /// The title's first-person view (`larp_hle::firstperson`): 0 off,
    /// 1 on.
    FirstPerson,
    /// Zoom with the left trigger and the D-pad (`kiroshi_zoom`).
    KiroshiZoom,
    /// Object detail distance lowered while zoomed (`kiroshi_zoom_detail`).
    KiroshiZoomDetail,
    /// The raw mouse aim evened out over frames (`mouse_smoothing`): 0 off,
    /// 1 low, 2 high.
    MouseSmoothing,
    /// Aiming in first person goes down the sights (`full_ads`).
    FullAds,
    /// Display language for the layer's menu, overlay and advisor
    /// (`larp_core::i18n`): index into `LANGUAGE_TAGS`, or `None` for auto.
    Language,
    /// A size, two u32 fields of the title's settings block: the width at
    /// `width_at`, the height at `height_at`. Its choices' values are
    /// [`size`]'s.
    OutputSize { width_at: usize, height_at: usize },
    /// A switch the layer reads once, before the title runs ([`Startup`]):
    /// an effect left out of the title's shaders, or HDR output. Its
    /// choices' values are 0 and 1.
    Startup(Startup),
}

/// An effect's switch: off, on, or in photo mode alone.
const PHOTO_SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0), c("photo", 2.0)];

/// The layer's switches read once, before the title runs: the PostFX
/// effects it can leave out of the title's shaders (`larp_gpu::postfx`)
/// and HDR10 output (`larp_gpu::hdr`). Ported from Darner's F1 menu rows
/// of the same switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Startup {
    /// The picture's own vignette.
    Vignette,
    /// The darkened top, bottom and sides of the screen.
    DarkEdges,
    /// Depth of field's blur.
    DepthOfField,
    /// The shimmer over hot ground and exhausts.
    HeatHaze,
    /// A full-screen texture over the picture (an experiment against a
    /// dark band at the top).
    ScreenOverlay,
    /// The haze variants of the in-scattering shaders (a blunt experiment
    /// against soft distant objects).
    HazeScatter,
    /// The bloom around bright things.
    Bloom,
    /// The coloured fringes at the picture's edges.
    ChromaticAberration,
    /// The black vignette (and moved metering spot) while aiming or moving
    /// fast: a patch of the title's code (`apps/larp` `effects.rs`).
    AimVignette,
    /// The lens flare: a patch of the title's code.
    LensFlare,
    /// HDR10 output (PQ, BT.2020) on a display Windows runs in HDR.
    Hdr,
    /// The title's pipelines of earlier runs made before it starts, in a
    /// window of the app's own (`apps/larp` `preload.rs`).
    Preload,
    /// Borderless full screen from the start: 0 off, 1 the picture's shape
    /// kept with bars, 2 stretched.
    Fullscreen,
    /// The title's button prompts: 0 its own Xbox buttons, 1 PlayStation
    /// symbols, 2 keyboard keys.
    Prompts,
    /// The mouse aim's turn per count, as a multiple of the base (live).
    MouseSens,
    /// DLSS Ray Reconstruction in DLSS Super Resolution's place (live).
    RayReconstruction,
    /// The mouse aim's raw counts go straight to the camera (on, the
    /// default) or through the pad's right stick (live).
    RawMouse,
    /// The output's shape: 0 16:9, 1 16:10, 2 21:9, 3 32:9, 4 4:3, 5 the
    /// monitor's (`apps/larp` `aspect.rs`).
    Aspect,
}

impl Startup {
    /// Whether it is an effect (on unless the player leaves it out), not
    /// a feature the player turns on.
    pub const fn is_effect(self) -> bool {
        !matches!(self, Startup::Hdr | Startup::Preload | Startup::Fullscreen | Startup::Prompts | Startup::Aspect | Startup::MouseSens | Startup::RawMouse | Startup::RayReconstruction)
    }
}

impl Target {
    /// The text of what the layer does with one of its own options left
    /// at default; `None` for a field of the title's, whose default is the
    /// title's value.
    pub const fn layer_default(self) -> Option<&'static str> {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => None,
            Target::Upscaler => Some("DLSS where the card has it, else FSR"),
            Target::UpscalerScale => Some("performance"),
            Target::Sharpening => Some("off"),
            Target::Lut => Some("off"),
            Target::Exposure => Some("0.0 EV"),
            Target::HudPlacement => Some("centered"),
            Target::HudScale => Some("100%"),
            Target::FieldOfView => Some("100% (native)"),
            Target::Reflex => Some("off; on with frame generation"),
            Target::FrameGeneration => Some("off"),
            Target::FrameGenerator => Some("DLSS where the card has it, else FSR"),
            Target::TextureDetail => Some("full"),
            Target::NvapiCvv => Some("off"),
            Target::Language => Some("auto"),
            Target::FirstPerson | Target::KiroshiZoom | Target::KiroshiZoomDetail | Target::FullAds | Target::MouseSmoothing => Some("off"),
            Target::Startup(Startup::Prompts) => Some("xbox"),
            Target::Startup(Startup::MouseSens) => Some("1x"),
            Target::Startup(Startup::RawMouse) => Some("on"),
            Target::Startup(Startup::Aspect) => Some("the resolution option's"),
            Target::Startup(which) => Some(if which.is_effect() { "on" } else { "off" }),
        }
    }

    /// Whether it sets fields of the title's settings block (else it is one
    /// of the layer's own options).
    pub const fn in_block(self) -> bool {
        match self {
            Target::Field { .. } | Target::OutputSize { .. } => true,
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
            | Target::Startup(_) => false,
        }
    }
}

/// A size as one number, a [`Choice`]'s value for [`Target::OutputSize`]:
/// width x 65536 + height. Both sides are below 65536, so the number is
/// below 2^32 and an f64 holds it exactly; [`size_of`] gives the two back.
pub const fn size(width: u32, height: u32) -> f64 {
    (width as u64 * 65536 + height as u64) as f64
}

/// The width and the height of a number made by [`size`].
pub fn size_of(v: f64) -> (u32, u32) {
    let n = v as u64;
    ((n >> 16) as u32, (n & 0xFFFF) as u32)
}

/// When a changed value reaches the game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// While it runs: the title does not list the field among those
    /// whose change needs a restart (`frame_settings_needs_restart_cmp`),
    /// and the change goes the way the title's own changes go (its
    /// settings manager's set, then its commit at the manager's update).
    Now,
    /// While it runs, by the title's frame reset: the title lists the
    /// field among those whose change it keeps apart
    /// (`frame_settings_needs_restart_cmp`). Its settings manager's set
    /// puts such a change into its restart-pending block and asks for a
    /// frame reset; at the next frame boundary the render thread commits
    /// the block, gives the alias pool back, runs the 48 callbacks that
    /// make the targets, pools and passes again from the current
    /// settings, and builds the pool anew (the frame reset).
    /// The change goes to the same set as one that takes
    /// effect at once.
    Reset,
    /// At the next start, for the reason given: the field's only reader
    /// runs once.
    Start(&'static str),
    /// At the next start, for the reason given: the layer reads the value
    /// once, before the title runs. Unlike [`When::Start`] the option is
    /// in the file and the menu, and the change is kept for the next start.
    NextStart(&'static str),
}

/// The page of the menu and the section of the file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// Fields whose effect was read in the title's code, and the layer's
    /// own option.
    Picture,
    /// Fields the title reads whose effect on this host is not known.
    Untested,
    /// Effects the layer can leave out of the picture, and HDR output;
    /// each is read at the next start.
    Effects,
}

/// One value offered: its text in the file and the menu, and the number
/// stored (as the field's kind; for one of the layer's own options, as its
/// [`Target`] says).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice {
    pub text: &'static str,
    pub value: f64,
}

/// One option of the file and the menu.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    /// The file's key (ours, not the title's).
    pub key: &'static str,
    pub page: Page,
    pub label: &'static str,
    /// What it does, in one line.
    pub about: &'static str,
    pub target: Target,
    pub choices: &'static [Choice],
    pub when: When,
    /// An environment variable that sets the same thing and wins over
    /// the file.
    pub env: Option<&'static str>,
}

impl Setting {
    /// Whether the option is given at the launch alone, by its environment
    /// variable: one the title takes only at its start ([`When::Start`]).
    pub const fn at_launch(&self) -> bool {
        matches!(self.when, When::Start(_))
    }
}

const fn c(text: &'static str, value: f64) -> Choice {
    Choice { text, value }
}

const SWITCH: &[Choice] = &[c("off", 0.0), c("on", 1.0)];
/// The title's quality levels (its enum table 0x146D70D18 also has
/// Custom 4 and Special 5, which are not offered).
const QUALITY: &[Choice] = &[c("low", 0.0), c("medium", 1.0), c("high", 2.0), c("ultra", 3.0)];

const fn field(at: usize, kind: Kind) -> Target {
    Target::Field { at, kind }
}

const fn untested(
    key: &'static str,
    label: &'static str,
    about: &'static str,
    at: usize,
    kind: Kind,
    choices: &'static [Choice],
    when: When,
) -> Setting {
    Setting { key, page: Page::Untested, label, about, target: field(at, kind), choices, when, env: None }
}

/// Every option, in the order of the file and the menu. Left out of the
/// title's graphics, advanced graphics and video parts: what the layer's
/// presentation decides on this host (adapter and output, the other
/// resolutions, refresh rate, the window, triple buffering) and the HDR
/// fields (HDR output is the layer's own `hdr` option, [`Startup::Hdr`]).
pub const SETTINGS: &[Setting] = &[
    Setting {
        key: "language",
        page: Page::Picture,
        label: "Language",
        about: "Display language for the menu, performance overlay and advisor. Takes effect immediately.",
        target: Target::Language,
        choices: &[
            c("en", 0.0),
            c("de", 1.0),
            c("fr", 2.0),
            c("pl", 3.0),
            c("tr", 4.0),
            c("zh-CN", 5.0),
            c("zh-TW", 6.0),
            c("es", 7.0),
            c("pt-BR", 8.0),
        ],
        when: When::Now,
        env: Some("LARP_LANGUAGE"),
    },
    Setting {
        key: "resolution",
        page: Page::Picture,
        label: "Resolution",
        about: "Output size the title renders at: its window, its back buffers and the targets sized from the output (the render size is a part of it).",
        // video.resolutionFullscreen: frame_settings_fill_device_cfg copies
        // it into the device config and takes the mode of that size from
        // the title's own fixed list (these five sizes; one not in it
        // becomes a listed one there, while the frame resets take the
        // setting as it is). rdev_init makes the window and the back
        // buffers at the config's size, once; nothing makes the back
        // buffers again for a changed size.
        target: Target::OutputSize { width_at: 0x654, height_at: 0x658 },
        choices: &[
            c("3840x2160", size(3840, 2160)),
            c("3440x1440", size(3440, 1440)),
            c("2560x1440", size(2560, 1440)),
            c("1920x1080", size(1920, 1080)),
            c("1664x936", size(1664, 936)),
            c("1280x720", size(1280, 720)),
        ],
        when: When::Start("the title makes its window and back buffers at this size once, at start"),
        env: Some("LARP_RESOLUTION"),
    },
    Setting {
        key: "frame_rate",
        page: Page::Picture,
        label: "Frame-rate cap",
        about: "Frames a second the title aims for: the frame interval it asks for and the least step of its game clock. 30, 40 and 60 are the title's own; any other rate (the file and LARP_FRAME_RATE take any whole number from 1 to 1000, 1000 being no cap) also sets the layer's frame clock to it (`larp_gpu::frame::ask_rate`).",
        // video.frameRateLimit: frame_settings_apply_display_q makes the
        // target interval and the game timer's least step from it at
        // every apply. Rates other than the title's three: ported from
        // Darner's frame_rate.rs (the title's frame time, own limiter and
        // least step all follow this field; the interval it asks of the
        // display does not go past the display's 60, so the layer's clock
        // takes the rate itself).
        target: field(0x660, Kind::U32),
        choices: &[
            c("20", 20.0),
            c("24", 24.0),
            c("25", 25.0),
            c("30", 30.0),
            c("40", 40.0),
            c("45", 45.0),
            c("48", 48.0),
            c("50", 50.0),
            c("60", 60.0),
            c("72", 72.0),
            c("75", 75.0),
            c("90", 90.0),
            c("100", 100.0),
            c("120", 120.0),
            c("144", 144.0),
            c("165", 165.0),
            c("180", 180.0),
            c("200", 200.0),
            c("240", 240.0),
            c("360", 360.0),
            c("unlocked", 1000.0),
        ],
        when: When::Now,
        env: Some("LARP_FRAME_RATE"),
    },
    Setting {
        key: "upscaler",
        page: Page::Picture,
        label: "Upscaler",
        about: "What upscales the picture: NVIDIA DLSS, AMD FSR (FSR 4 on the AMD cards that have it, else FSR 3.1), DittoSR (dittosr\\ beside larp.exe, or LARP_DITTOSR_PATH), in place of the title's own, which renders at two thirds of the output size (off).",
        target: Target::Upscaler,
        choices: &[c("off", 0.0), c("dlss", 1.0), c("fsr", 2.0), c("dittosr", 3.0)],
        when: When::Reset,
        env: Some("LARP_UPSCALER"),
    },
    Setting {
        key: "upscaler_mode",
        page: Page::Picture,
        label: "Upscaler mode",
        about: "Render size while DLSS, FSR or DittoSR upscales, each side as a part of the output's: native 1 (anti-aliasing alone), ultra quality 0.77, quality 0.667, balanced 0.58, performance 0.5, ultra performance 0.333, to the nearest multiple of 16 pixels.",
        target: Target::UpscalerScale,
        choices: &[
            c("native", 1.0),
            c("ultra quality", 0.77),
            c("quality", 2.0 / 3.0),
            c("balanced", 0.58),
            c("performance", 0.5),
            c("ultra performance", 1.0 / 3.0),
        ],
        when: When::Reset,
        env: Some("LARP_UPSCALER_SCALE"),
    },
    Setting {
        key: "upscaler_sharpening",
        page: Page::Picture,
        label: "Upscaler sharpening",
        about: "Sharpening of the upscaled picture: FSR's own under FSR, NVIDIA Image Scaling's (or AMD FidelityFX CAS with LARP_SHARPEN_MODE=cas) under DLSS / DLSS-RR, none with the title's own upscaler. DittoSR sharpens by its own dittosr.ini (sharpness). The title's own sharpening never runs with an upscaler.",
        target: Target::Sharpening,
        choices: &[
            c("off", 0.0),
            c("0.1", 0.1),
            c("0.2", 0.2),
            c("0.3", 0.3),
            c("0.4", 0.4),
            c("0.5", 0.5),
            c("0.6", 0.6),
            c("0.7", 0.7),
            c("0.8", 0.8),
            c("0.9", 0.9),
            c("1", 1.0),
        ],
        when: When::Now,
        env: Some("LARP_SHARPENING"),
    },
    Setting {
        key: "color_lut",
        page: Page::Picture,
        label: "Color LUT",
        about: "A colour lookup table on the 3D picture, not the HUD: off, agx-hdr1000 (an AgX HDR look that ships with Larper), log-c3 (the log values as the signal, for HDR screenshots to grade), or the name of a .cube file in bin\\luts without its extension (.log: ARRI LogC3 input, .log.pq: LogC3 in and HDR10 PQ out, .di: DaVinci Intermediate input, .raw: all need HDR on, and the HUD then appears in SDR; see luts\\README.txt).",
        target: Target::Lut,
        // The files found are added when the settings are read.
        choices: &[c("off", 0.0)],
        when: When::Now,
        env: Some("LARP_LUT"),
    },
    Setting {
        key: "hud_placement",
        page: Page::Picture,
        label: "HUD placement",
        about: "Experimental radar placement on native ultrawide output.",
        target: Target::HudPlacement,
        choices: &[c("centered", 0.0), c("screen edges", 1.0)],
        when: When::Now,
        env: Some("LARP_HUD_PLACEMENT"),
    },
    Setting {
        key: "hud_scale",
        page: Page::Picture,
        label: "HUD scale",
        about: "Experimental radar size, anchored at the bottom left.",
        target: Target::HudScale,
        choices: &[c("50%", 0.5), c("75%", 0.75), c("100%", 1.0), c("125%", 1.25), c("150%", 1.5)],
        when: When::Now,
        env: Some("LARP_HUD_SCALE"),
    },
    Setting {
        key: "exposure",
        page: Page::Picture,
        label: "Exposure (EV)",
        about: "Live brightness offset in EV for the finished picture (-2.0 to +2.0 EV). Works immediately without restarting.",
        target: Target::Exposure,
        choices: &[
            c("-2.0", -2.0),
            c("-1.5", -1.5),
            c("-1.0", -1.0),
            c("-0.75", -0.75),
            c("-0.5", -0.5),
            c("-0.25", -0.25),
            c("0.0", 0.0),
            c("+0.25", 0.25),
            c("+0.5", 0.5),
            c("+0.75", 0.75),
            c("+1.0", 1.0),
            c("+1.5", 1.5),
            c("+2.0", 2.0),
        ],
        when: When::Now,
        env: Some("LARP_EXPOSURE"),
    },
    Setting {
        key: "frame_generation",
        page: Page::Picture,
        label: "Frame generation",
        about: "Pictures generated between the title's frames: one, two or three to each (2x to 4x; FSR and DittoSR make one). Needs DLSS, FSR or DittoSR upscaling.",
        target: Target::FrameGeneration,
        choices: &[c("off", 0.0), c("2x", 1.0), c("3x", 2.0), c("4x", 3.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATION"),
    },
    Setting {
        key: "frame_generator",
        page: Page::Picture,
        label: "Frame generator",
        about: "What generates the pictures between the title's frames: NVIDIA DLSS frame generation, AMD FSR's, MVFG, the layer's own (any card, up to 4x), or DittoSR's (its ini's frame_gen=1), or Skodar (NVIDIA DLSS frame generation through Streamline, whose swap chain shows and paces the frames; RTX 40 and 50, Streamline's files in bin\\streamline). On an RTX 40 or 50 with those files DLSS is Skodar too. A change to or from DLSS or Skodar takes effect at the next start. Each works with each upscaler.",
        target: Target::FrameGenerator,
        choices: &[c("dlss", 1.0), c("fsr", 2.0), c("mvfg", 3.0), c("ditto", 4.0), c("skodar", 5.0)],
        when: When::Now,
        env: Some("LARP_FRAME_GENERATOR"),
    },
    Setting {
        key: "reflex",
        page: Page::Picture,
        label: "NVIDIA Reflex",
        about: "The driver starts each frame's game tick as late as the card can take the frame, so what the pad does shows sooner. Boost also holds the card at its highest clock. NVIDIA cards.",
        target: Target::Reflex,
        choices: &[c("off", 0.0), c("on", 1.0), c("boost", 2.0)],
        when: When::Now,
        env: Some("LARP_REFLEX"),
    },
    Setting {
        key: "texture_detail",
        page: Page::Picture,
        label: "Texture detail",
        about: "Streamed textures one or two levels coarser than the title asks for, at every distance: each level down takes about three quarters off the nearest textures' memory on the card. For a card whose memory fills (the VRAM row of the panel, F3).",
        target: Target::TextureDetail,
        choices: &[c("full", 0.0), c("1 level down", 1.0), c("2 levels down", 2.0)],
        when: When::Now,
        env: Some("LARP_TEXTURE_DETAIL"),
    },
    Setting {
        key: "nvapi_cvv",
        page: Page::Picture,
        label: "NVAPI CPU-Visible VRAM (CVV)",
        about: "Opt-in NVIDIA NVAPI CPU-visible VRAM for NVIDIA GPUs with Resizable BAR / expanded BAR1 (> 256 MiB) when D3D12 GPU_UPLOAD is unavailable (e.g. RTX 20 Turing or Windows 10 / pre-24H2 RTX 30/40/50). Off by default; takes effect on next start.",
        target: Target::NvapiCvv,
        choices: &[c("off", 0.0), c("on", 1.0)],
        when: When::Start("host GPU upload buffers are chosen once at device startup"),
        env: Some("LARP_CVV"),
    },
    Setting {
        key: "field_of_view",
        page: Page::Picture,
        label: "Field of view",
        about: "The camera's field of view as a percent of the title's own, on foot and driving (100% is native). Conflicts with worldsmith's FOV slider. From worldsmith by worldsmithh (GPL-3.0-or-later). Game build 1.0.2.1 only.",
        target: Target::FieldOfView,
        choices: &[c("2%", 2.0), c("5%", 5.0), c("10%", 10.0), c("15%", 15.0), c("20%", 20.0), c("25%", 25.0), c("30%", 30.0), c("40%", 40.0), c("50%", 50.0), c("60%", 60.0), c("70%", 70.0), c("80%", 80.0), c("90%", 90.0), c("100% (native)", 100.0), c("110%", 110.0), c("120%", 120.0), c("130%", 130.0), c("140%", 140.0), c("150%", 150.0), c("160%", 160.0), c("170%", 170.0), c("180%", 180.0), c("190%", 190.0), c("200%", 200.0), c("225%", 225.0), c("250%", 250.0), c("275%", 275.0), c("300%", 300.0)],
        when: When::Now,
        env: Some("LARP_FOV"),
    },
    Setting {
        key: "first_person",
        page: Page::Picture,
        label: "First-person view button",
        about: "Opts in to the View button (the touchpad's click) as a fourth step of the title's camera cycle: after its three views, first person, held through the title's own view request as worldsmith by worldsmithh does (GPL-3.0-or-later). Conflicts with worldsmith's first person toggle. Game build 1.0.2.1 only.",
        target: Target::FirstPerson,
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_FIRST_PERSON"),
    },
    Setting {
        key: "kiroshi_zoom",
        page: Page::Picture,
        label: "Kiroshi Optics Zoom",
        about: "Hold L2/LT and press the D-pad up to zoom in, down to zoom out; let go of L2/LT to return. The idea is from the Kiroshi optics of Cyberpunk 2077 (CD Projekt Red). Game build 1.0.2.1 only.",
        target: Target::KiroshiZoom,
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_KIROSHI_ZOOM"),
    },
    Setting {
        key: "kiroshi_zoom_detail",
        page: Page::Picture,
        label: "Zoom performance",
        about: "While Kiroshi Optics Zoom is zoomed in, lowers the object detail distance, more at each step. Distant objects look less detailed through the zoom.",
        target: Target::KiroshiZoomDetail,
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_KIROSHI_ZOOM_DETAIL"),
    },
    Setting {
        key: "mouse_smoothing",
        page: Page::Picture,
        label: "Mouse smoothing",
        about: "Spreads the raw mouse's movement over a few frames, so the camera starts, stops and turns evenly, as with a stick. For a camera that stutters or a character that distorts with frame generation. The camera turns as far as without it, a little later. Only with raw mouse input on.",
        target: Target::MouseSmoothing,
        choices: &[c("off", 0.0), c("low", 1.0), c("high", 2.0)],
        when: When::Now,
        env: Some("LARP_MOUSE_SMOOTHING"),
    },
    Setting {
        key: "full_ads",
        page: Page::Picture,
        label: "Full ADS in first person",
        about: "Aiming with L2/LT in first person goes straight down the sights: the right stick click that does it is pressed for you. Controller only. Game build 1.0.2.1 only.",
        target: Target::FullAds,
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_FULL_ADS"),
    },
    Setting {
        key: "vignette",
        page: Page::Effects,
        label: "Vignette",
        about: "The picture's own vignette. Off leaves it out of the title's shaders; switched while the title runs. LARP_NO_VIGNETTE=1 turns it off. Photo keeps it in photo mode and leaves it out of play.",
        target: Target::Startup(Startup::Vignette),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_VIGNETTE"),
    },
    Setting {
        key: "dark_edges",
        page: Page::Effects,
        label: "Dark screen edges",
        about: "The darkening of the top, bottom and sides of the screen. Off leaves it out of the title's shaders. LARP_NO_SCREEN_GRADIENT=1 turns it off. Photo keeps it in photo mode and leaves it out of play.",
        target: Target::Startup(Startup::DarkEdges),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_SCREEN_GRADIENT"),
    },
    Setting {
        key: "bloom",
        page: Page::Effects,
        label: "Bloom",
        about: "The glow around bright things. Off leaves it out of the title's shaders; photo keeps it in photo mode and leaves it out of play. LARP_NO_BLOOM=1 turns it off.",
        target: Target::Startup(Startup::Bloom),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_BLOOM"),
    },
    Setting {
        key: "chromatic_aberration",
        page: Page::Effects,
        label: "Chromatic aberration",
        about: "The coloured fringes toward the picture's edges, from the lens pass. Off samples red, green and blue together; the lens distortion stays. Photo keeps it in photo mode and leaves it out of play. LARP_NO_CHROMATIC_ABERRATION=1 turns it off.",
        target: Target::Startup(Startup::ChromaticAberration),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_CHROMATIC_ABERRATION"),
    },
    Setting {
        key: "depth_of_field",
        page: Page::Effects,
        label: "Depth of field",
        about: "The blur of what is nearer or farther than the focus. Off leaves it out of the title's shaders; photo keeps it in photo mode and leaves it out of play. LARP_NO_DOF=1 turns it off.",
        target: Target::Startup(Startup::DepthOfField),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_DOF"),
    },
    Setting {
        key: "heat_haze",
        page: Page::Effects,
        label: "Heat haze",
        about: "The shimmer over hot ground and exhausts (an experiment: the haze mask's shader is emptied). Off leaves it out. LARP_NO_HEAT_HAZE=1 turns it off. Photo keeps it in photo mode and leaves it out of play.",
        target: Target::Startup(Startup::HeatHaze),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_HEAT_HAZE"),
    },
    Setting {
        key: "screen_overlay",
        page: Page::Effects,
        label: "Screen overlay",
        about: "The full-screen texture over the picture (an experiment against a dark band at the top). Off leaves it out of the title's shaders. LARP_NO_SCREEN_OVERLAY=1 turns it off. Photo keeps it in photo mode and leaves it out of play.",
        target: Target::Startup(Startup::ScreenOverlay),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_SCREEN_OVERLAY"),
    },
    Setting {
        key: "haze_scatter",
        page: Page::Effects,
        label: "Haze scattering",
        about: "The haze variants of the in-scattering shaders (a blunt experiment against soft distant objects). Off skips them. LARP_NO_HAZE_SCATTER=1 turns it off. Photo keeps it in photo mode and leaves it out of play.",
        target: Target::Startup(Startup::HazeScatter),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_HAZE_SCATTER"),
    },
    Setting {
        key: "aim_vignette",
        page: Page::Effects,
        label: "Aim and speed vignette",
        about: "The black vignette and moved metering spot while aiming or moving fast. Off: the title's exposure code applies neither (its modifier is given a strength the game's own apply refuses). LARP_NO_AIM_VIGNETTE=1 turns it off. Photo keeps it in photo mode and leaves it out of play.",
        target: Target::Startup(Startup::AimVignette),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_AIM_VIGNETTE"),
    },
    Setting {
        key: "lens_flare",
        page: Page::Effects,
        label: "Lens flare",
        about: "The lens flare. Off: the photo mode's no-flare modifier is applied at full strength every frame, by a stub of machine code placed after the title's post-effect call. LARP_NO_LENS_FLARE=1 turns it off. Photo keeps it in photo mode and leaves it out of play.",
        target: Target::Startup(Startup::LensFlare),
        choices: PHOTO_SWITCH,
        when: When::Now,
        env: Some("LARP_NO_LENS_FLARE"),
    },
    Setting {
        key: "hdr",
        page: Page::Effects,
        label: "HDR10 output",
        about: "On: the title renders HDR10 (PQ, BT.2020) for the display's brightness, and the interface and panels are brought into PQ. Turn HDR on in Windows first; else the title stays SDR. LARP_HDR_PAPER_WHITE sets the interface's nits (80 to 500, 150).",
        target: Target::Startup(Startup::Hdr),
        choices: SWITCH,
        when: When::NextStart("the display and the swap chain's colour space are set up once, at start"),
        env: Some("LARP_HDR"),
    },
    Setting {
        key: "aspect_ratio",
        page: Page::Picture,
        label: "Aspect ratio",
        about: "The shape of the output, at 1440 lines (16:9 2560x1440, 16:10 2304x1440, 21:9 3440x1440, 32:9 5120x1440, 4:3 1920x1440), with the title's interface laid out for it; auto takes the main monitor's shape. It takes the place of the resolution option's size. Not on a Series S. LARP_UI_LAYOUT=0 leaves it out.",
        target: Target::Startup(Startup::Aspect),
        choices: &[c("16:9", 0.0), c("16:10", 1.0), c("21:9", 2.0), c("32:9", 3.0), c("4:3", 4.0), c("auto", 5.0)],
        when: When::NextStart("the output size and the interface's layout are set once, before the title runs"),
        env: Some("LARP_ASPECT"),
    },
    Setting {
        key: "button_prompts",
        page: Page::Picture,
        label: "On-screen button prompts",
        about: "The pictures of the title's button prompts: its own Xbox buttons, a PlayStation pad's symbols, or keyboard keys (the keys bindings.ini binds with mouse and keyboard on, else the keyboard's stand-in pad's). Prompts do not follow rebinding or a device change while playing.",
        target: Target::Startup(Startup::Prompts),
        choices: &[c("xbox", 0.0), c("playstation", 1.0), c("keyboard", 2.0)],
        when: When::NextStart("the title's prompt pictures are made once, before it runs"),
        env: Some("LARP_BUTTON_PROMPTS"),
    },
    Setting {
        key: "raw_mouse_input",
        page: Page::Picture,
        label: "Raw mouse input",
        about: "On: the mouse's raw movement turns the camera 1:1, with no stick, dead zone, smoothing or acceleration. Off: the mouse moves the pad's right stick instead. Only with mouse and keyboard aiming through the title's look (bindings.ini's NativeAim).",
        target: Target::Startup(Startup::RawMouse),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_RAW_MOUSE"),
    },
    Setting {
        key: "mouse_sensitivity",
        page: Page::Picture,
        label: "Mouse sensitivity",
        about: "How far the camera turns for the mouse's move, as a multiple of the base 1:1 aim. Only with mouse and keyboard aiming through the title's look (bindings.ini's NativeAim).",
        target: Target::Startup(Startup::MouseSens),
        choices: &[c("0.25x", 0.25), c("0.5x", 0.5), c("0.75x", 0.75), c("1x", 1.0), c("1.25x", 1.25), c("1.5x", 1.5), c("2x", 2.0), c("3x", 3.0), c("4x", 4.0)],
        when: When::Now,
        env: Some("LARP_MOUSE_SENS"),
    },
    Setting {
        key: "fullscreen",
        page: Page::Untested,
        label: "Fullscreen",
        about: "Off: the title's window stays a window (Alt+Enter still switches). On: a borderless window over the screen from the start, the picture keeping its shape, with black bars where the screen is of another shape. Stretched: the picture fills the screen whatever its shape. LARP_FULLSCREEN_RES=WIDTHxHEIGHT sets the area covered; LARP_FULLSCREEN_BARS=0 shows the desktop behind the bars.",
        target: Target::Startup(Startup::Fullscreen),
        choices: &[c("off", 0.0), c("on", 1.0), c("stretched", 2.0)],
        when: When::NextStart("the window is made borderless once, as the title makes it"),
        env: Some("LARP_FULLSCREEN"),
    },
    Setting {
        key: "ray_reconstruction",
        page: Page::Untested,
        label: "Ray reconstruction",
        about: "NVIDIA DLSS Ray Reconstruction in place of DLSS Super Resolution: it denoises as it upscales. Needs the upscaler set to DLSS and an RTX card; frames without its inputs fall back to DLSS.",
        target: Target::Startup(Startup::RayReconstruction),
        choices: SWITCH,
        when: When::Now,
        env: Some("LARP_RAY_RECONSTRUCTION"),
    },
    Setting {
        key: "preload_shaders",
        page: Page::Untested,
        label: "Preload shaders",
        about: "On: the pipelines the title made in earlier runs are made before it starts, in a window that shows how far it is (Play now starts the title at once). Off: they are made while the title waits at its menu. The window shows only when something is new since the last finished preload; LARP_PRELOAD=1 shows it always.",
        target: Target::Startup(Startup::Preload),
        choices: SWITCH,
        when: When::NextStart("the pipelines are made once, before the title starts"),
        env: Some("LARP_PRELOAD_SHADERS"),
    },
    Setting {
        key: "scaling_mode",
        page: Page::Picture,
        label: "Render scale (title's)",
        about: "The title's own render size as a part of the output size; while DLSS or FSR upscales its size is used instead.",
        // advancedGraphics.scalingMode: frame_render_ratio_by_mode_q.
        target: field(0x594, Kind::I32),
        choices: &[
            c("1/1", 0.0),
            c("1/2", 1.0),
            c("2/3", 2.0),
            c("3/4", 3.0),
            c("4/5", 4.0),
            c("5/6", 5.0),
            c("7/8", 6.0),
            c("9/10", 7.0),
            c("11/12", 8.0),
            c("14/15", 9.0),
            c("29/30", 10.0),
        ],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "taa",
        page: Page::Picture,
        label: "Temporal anti-aliasing",
        about: "The title's temporal anti-aliasing: 0 turns it off, above 0 on. Default leaves the game's own value unchanged.",
        // graphics.taa: frame_settings_apply_sharpen_taa_fsr (> 0, == 1).
        target: field(0x4CC, Kind::I32),
        choices: &[c("0", 0.0), c("1", 1.0), c("2", 2.0)],
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur",
        page: Page::Picture,
        label: "Motion blur",
        about: "The title's motion blur.",
        // advancedGraphics.motionBlur: frame_settings_apply_motion_blur.
        target: field(0x56C, Kind::Bool),
        choices: SWITCH,
        when: When::Reset,
        env: None,
    },
    Setting {
        key: "motion_blur_limit",
        page: Page::Picture,
        label: "Motion blur limit",
        about: "Longest blur, the limit of the motion blur's length (the title's default is 16).",
        // advancedGraphics.motionBlurLimit: read every frame by
        // frame_settings_apply_motion_blur.
        target: field(0x570, Kind::F32),
        choices: &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "motion_blur_scale",
        page: Page::Picture,
        label: "Motion blur scale",
        about: "Strength of the motion blur, a factor on its length (the title's default is 1).",
        target: field(0x574, Kind::F32),
        choices: &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0)],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "gamma",
        page: Page::Picture,
        label: "Gamma",
        about: "The picture's gamma, 2.4 at the title's default of 15 (gamma x 0.0533 + 1.6).",
        // graphics.gamma: frame_render_settings_init_q at the renderer's
        // start, and frame_settings_listener_gamma_q, a listener of the
        // settings manager's, at every apply that changes it.
        target: field(0x490, Kind::U32),
        choices: &[
            c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("5", 5.0), c("6", 6.0), c("7", 7.0),
            c("8", 8.0), c("9", 9.0), c("10", 10.0), c("11", 11.0), c("12", 12.0), c("13", 13.0), c("14", 14.0),
            c("15", 15.0), c("16", 16.0), c("17", 17.0), c("18", 18.0), c("19", 19.0), c("20", 20.0), c("21", 21.0),
            c("22", 22.0), c("23", 23.0), c("24", 24.0), c("25", 25.0), c("26", 26.0), c("27", 27.0), c("28", 28.0),
            c("29", 29.0), c("30", 30.0),
        ],
        when: When::Now,
        env: None,
    },
    Setting {
        key: "sync_interval",
        page: Page::Picture,
        label: "Sync interval",
        about: "Display refreshes a frame; it sets the frame rate only while the frame-rate cap is 0.",
        // video.vSync: frame_settings_target_fps.
        target: field(0x664, Kind::U32),
        choices: &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)],
        when: When::Reset,
        env: None,
    },
    untested("desired_fps", "Desired frame rate", "A frame rate the title keeps beside the cap; no reader of it was found.", 0x49c, Kind::U32, &[c("30", 30.0), c("40", 40.0), c("60", 60.0)], When::Now),
    untested("directional_shadow_quality", "Sun shadow quality", "Quality of the sun's shadows.", 0x4a0, Kind::I32, QUALITY, When::Reset),
    untested("global_illumination_quality", "Global illumination quality", "Quality of the global illumination.", 0x4a8, Kind::I32, QUALITY, When::Reset),
    untested("lighting_quality", "Lighting quality", "Quality of the lighting.", 0x4b4, Kind::I32, QUALITY, When::Now),
    untested("local_shadow_quality", "Local shadow quality", "Quality of the shadows of local lights.", 0x4b8, Kind::I32, QUALITY, When::Reset),
    untested("mirror_quality", "Mirror quality", "Quality of mirror reflections.", 0x4bc, Kind::I32, QUALITY, When::Reset),
    untested("particle_quality", "Particle quality", "Quality of particles.", 0x4c0, Kind::I32, QUALITY, When::Now),
    untested("reflection_quality", "Reflection quality", "Quality of reflections.", 0x4c4, Kind::I32, QUALITY, When::Reset),
    untested("subsurface_scatter_quality", "Subsurface scattering", "Quality of subsurface scattering (skin and the like).", 0x4c8, Kind::I32, QUALITY, When::Reset),
    untested("tessellation", "Tessellation", "Tessellation level.", 0x4d0, Kind::I32, QUALITY, When::Now),
    untested("texture_quality", "Texture quality", "Texture quality; no reader of it was found.", 0x4d4, Kind::I32, QUALITY, When::Now),
    untested("volumetrics_quality", "Volumetrics quality", "Quality of volumetric effects (fog, light shafts).", 0x4d8, Kind::I32, QUALITY, When::Now),
    untested("water_quality", "Water quality", "Quality of water.", 0x4dc, Kind::I32, QUALITY, When::Now),
    untested("async_compute_enabled", "Asynchronous compute", "Lets the title run work on its asynchronous compute queue.", 0x4f0, Kind::Bool, SWITCH, When::Now),
    untested("alpha_transmission", "Light through thin surfaces", "Quality of light through thin surfaces (leaves, cloth).", 0x4f4, Kind::I32, QUALITY, When::Now),
    untested("bvh_quality", "Ray-tracing structure quality", "Quality of the ray-tracing structures.", 0x4f8, Kind::I32, QUALITY, When::Now),
    untested("damage_models_enabled", "Damage models", "Damage models of vehicles and objects.", 0x4fc, Kind::Bool, SWITCH, When::Now),
    untested("decal_quality", "Decal quality", "Quality of decals.", 0x500, Kind::I32, QUALITY, When::Now),
    untested("decoration_resolution_shift", "Decoration texture shift", "Resolution of decoration textures, as a power-of-two shift down.", 0x504, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Reset),
    untested("deepsurface_quality", "Deep surface quality", "Quality of deep surfaces (snow, mud, sand that deforms).", 0x508, Kind::I32, QUALITY, When::Reset),
    untested("directional_screen_space_shadow_quality", "Sun screen-space shadows", "Quality of the sun's screen-space shadows.", 0x50c, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("fur_display_quality", "Fur display quality", "Quality of fur.", 0x514, Kind::I32, QUALITY, When::Now),
    untested("grass_lod", "Grass detail distance", "Distance scale of grass detail.", 0x518, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("0.8", 0.8), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("hair_gpu_memory_budget", "Hair memory budget", "Memory budget of hair on the card.", 0x51c, Kind::I32, QUALITY, When::Now),
    untested("hair_simulation_quality", "Hair simulation quality", "Quality of the hair simulation.", 0x520, Kind::I32, QUALITY, When::Now),
    untested("lod_scale", "Object detail distance", "Distance scale of object detail.", 0x524, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_global", "Texture distance, all", "Texture detail distance scale, all textures.", 0x528, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_mat_high", "Texture distance, high mat.", "Texture detail distance scale, high-detail materials.", 0x52c, Kind::F32, &[c("0.0625", 0.0625), c("0.125", 0.125), c("0.1875", 0.1875), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested("tex_lod_scale_mat_med", "Texture distance, medium mat.", "Texture detail distance scale, medium-detail materials.", 0x530, Kind::F32, &[c("0.125", 0.125), c("0.25", 0.25), c("0.375", 0.375), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("2", 2.0)], When::Now),
    untested("tex_lod_scale_mat_low", "Texture distance, low mat.", "Texture detail distance scale, low-detail materials.", 0x534, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_buildings", "Texture distance, buildings", "Texture detail distance scale, buildings.", 0x538, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_objects", "Texture distance, objects", "Texture detail distance scale, objects.", 0x53c, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_hd", "Texture distance, HD models", "Texture detail distance scale, high-detail models.", 0x540, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_orphan_hd", "Texture distance, lone HD", "Texture detail distance scale, high-detail models without a parent.", 0x544, Kind::F32, &[c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("tex_lod_scale_lod", "Texture distance, distant", "Texture detail distance scale, distant models.", 0x548, Kind::F32, &[c("0.5", 0.5), c("1", 1.0), c("1.5", 1.5), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested("tex_lod_scale_slod1", "Texture distance, far 1", "Texture detail distance scale, far models, level 1.", 0x54c, Kind::F32, &[c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("16", 16.0)], When::Now),
    untested("tex_lod_scale_slod2", "Texture distance, far 2", "Texture detail distance scale, far models, level 2.", 0x550, Kind::F32, &[c("2", 2.0), c("4", 4.0), c("6", 6.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("32", 32.0)], When::Now),
    untested("tex_lod_scale_slod3", "Texture distance, far 3", "Texture detail distance scale, far models, level 3.", 0x554, Kind::F32, &[c("4", 4.0), c("8", 8.0), c("12", 12.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("64", 64.0)], When::Now),
    untested("tex_lod_scale_slod4", "Texture distance, far 4", "Texture detail distance scale, far models, level 4.", 0x558, Kind::F32, &[c("8", 8.0), c("16", 16.0), c("24", 24.0), c("32", 32.0), c("48", 48.0), c("64", 64.0), c("128", 128.0)], When::Now),
    untested("small_cull_threshold", "Small object cull size", "Size under which small objects are not drawn.", 0x55c, Kind::F32, &[c("0", 0.0), c("0.5", 0.5), c("1", 1.0), c("2", 2.0), c("4", 4.0)], When::Now),
    untested("max_tex_upgrades_per_frame", "Texture upgrades a frame", "Texture detail upgrades the streamer makes a frame at most.", 0x560, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("5", 5.0), c("10", 10.0), c("20", 20.0), c("40", 40.0)], When::Now),
    untested("texture_streaming_quality", "Texture streaming quality", "Quality of texture streaming.", 0x564, Kind::I32, QUALITY, When::Now),
    untested("lens_flares_screen_res_div_exponent", "Lens flare resolution shift", "Resolution of lens flares, as a power-of-two division of the screen.", 0x568, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0)], When::Now),
    untested("ped_max_texture_quality", "People texture limit", "Highest texture quality of people.", 0x57c, Kind::I32, QUALITY, When::Now),
    untested("ped_prop_max_texture_quality", "People props texture limit", "Highest texture quality of people's props.", 0x580, Kind::I32, QUALITY, When::Now),
    untested("pom_quality", "Parallax occlusion quality", "Quality of parallax occlusion mapping.", 0x584, Kind::I32, QUALITY, When::Now),
    untested("rt_directional_shadows", "Ray-traced sun shadows", "Ray-traced shadows of the sun. May cause artifacts with hair.", 0x588, Kind::I32, QUALITY, When::NextStart("the game takes this up only as it starts")),
    untested("rt_local_shadows", "Ray-traced local shadows", "Ray-traced shadows of local lights. May cause pixelated shadows and other artifacts.", 0x58c, Kind::I32, QUALITY, When::NextStart("the game takes this up only as it starts")),
    untested("rt_lod_light_shadows", "Ray-traced distant lights", "Ray-traced shadows of distant lights.", 0x590, Kind::Bool, SWITCH, When::Now),
    untested("rt_dynamic_shadows", "Ray-traced moving shadows", "Ray-traced shadows of moving objects.", 0x591, Kind::Bool, SWITCH, When::Now),
    untested("shadow_alpha_shadow_quality", "See-through shadow quality", "Quality of shadows of see-through surfaces.", 0x59c, Kind::I32, QUALITY, When::Now),
    untested("shadow_alpha_tinted_shadows", "Tinted see-through shadows", "Tinted shadows of see-through surfaces.", 0x5a0, Kind::Bool, SWITCH, When::Now),
    untested("shadow_grass_shadows", "Grass shadows", "Quality of grass shadows.", 0x5a4, Kind::I32, QUALITY, When::Now),
    untested("shadow_long_shadows", "Long shadows", "Long shadows.", 0x5a8, Kind::Bool, SWITCH, When::Now),
    untested("shadow_particle_shadows", "Particle shadows", "Shadows of particles.", 0x5a9, Kind::Bool, SWITCH, When::Now),
    untested("shadow_soft_shadows", "Soft shadows", "Soft shadows.", 0x5ac, Kind::I32, QUALITY, When::Reset),
    untested("sharpen_intensity", "Sharpening strength (adv.)", "A second sharpening strength, of the advanced part; no reader of it was found.", 0x5b4, Kind::F32, &[c("0", 0.0), c("0.25", 0.25), c("0.5", 0.5), c("0.75", 0.75), c("1", 1.0), c("1.25", 1.25), c("1.5", 1.5), c("2", 2.0)], When::Now),
    untested("ssro_sample_count", "Screen-space samples", "Samples of the screen-space reflection and occlusion.", 0x5b8, Kind::I32, &[c("1", 1.0), c("2", 2.0), c("4", 4.0), c("8", 8.0)], When::Now),
    untested("transfer_queues_enabled", "Transfer queues", "Lets the title use its transfer queues.", 0x5c4, Kind::Bool, SWITCH, When::Now),
    untested("tree_quality", "Tree quality", "Quality of trees.", 0x5c8, Kind::I32, QUALITY, When::Now),
    untested("tree_tessellation_enabled", "Tree tessellation", "Tessellation of trees.", 0x5cc, Kind::Bool, SWITCH, When::Now),
    untested("imposter_quality", "Imposter quality", "Quality of imposters (flat stand-ins for distant objects).", 0x5d0, Kind::I32, QUALITY, When::Now),
    untested("vehicle_lod_bias", "Vehicle detail bias", "Detail bias of vehicles.", 0x5d4, Kind::F32, &[c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
    untested("vehicle_max_texture_quality", "Vehicle texture limit", "Highest texture quality of vehicles.", 0x5d8, Kind::I32, QUALITY, When::Now),
    untested("vehicle_hd_count", "High-detail vehicles", "Vehicles in high detail at once.", 0x5dc, Kind::I32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0), c("4", 4.0), c("6", 6.0), c("8", 8.0)], When::Now),
    untested("volumetrics_lighting_quality", "Volumetric lighting quality", "Quality of the lighting of volumetric effects.", 0x5e0, Kind::I32, QUALITY, When::Reset),
    untested("volumetrics_raymarch_resolution_unclamped", "Volumetric full resolution", "Ray marching of volumetric effects at an unclamped resolution.", 0x5e8, Kind::Bool, SWITCH, When::Reset),
    untested("water_lighting_quality", "Water lighting quality", "Quality of the lighting of water.", 0x5ec, Kind::I32, QUALITY, When::Reset),
    untested("water_reflection_res_x", "Water reflection width", "Width of the water reflection.", 0x5f0, Kind::I32, &[c("256", 256.0), c("512", 512.0), c("1024", 1024.0), c("2048", 2048.0)], When::Now),
    untested("water_reflection_res_y", "Water reflection height", "Height of the water reflection.", 0x5f4, Kind::I32, &[c("128", 128.0), c("256", 256.0), c("512", 512.0), c("1024", 1024.0)], When::Now),
    untested("water_reflection_ssr", "Water screen-space reflection", "Screen-space reflections on water.", 0x5f8, Kind::Bool, SWITCH, When::Now),
    untested("water_simulation_quality", "Water simulation quality", "Quality of the water simulation.", 0x604, Kind::I32, QUALITY, When::Reset),
    untested("water_surface_wave_sim_quality", "Water wave simulation", "Quality of the water surface wave simulation.", 0x608, Kind::I32, QUALITY, When::Now),
    untested("water_tessellation_quality", "Water tessellation", "Tessellation of water.", 0x60c, Kind::I32, QUALITY, When::Now),
    untested("weapon_max_texture_quality", "Weapon texture limit", "Highest texture quality of weapons.", 0x610, Kind::I32, QUALITY, When::Now),
    untested("world_height_shadow_quality", "Height-map shadow quality", "Quality of the world height-map shadows.", 0x614, Kind::F32, &[c("0", 0.0), c("1", 1.0), c("2", 2.0), c("3", 3.0)], When::Now),
    untested("map_msaa", "Map multisampling", "Multisampling of the map.", 0x618, Kind::Bool, SWITCH, When::Now),
    untested("vrs_enabled", "Variable-rate shading", "Variable-rate shading.", 0x619, Kind::Bool, SWITCH, When::Now),
    untested("timecycle_quality", "Time-of-day quality", "Quality of the time-of-day effects.", 0x61c, Kind::I32, QUALITY, When::Now),
    untested("manual_mip_bias", "Texture level bias", "Texture level bias added by hand (below 0 sharper, above 0 blurrier).", 0x620, Kind::F32, &[c("-2", -2.0), c("-1.5", -1.5), c("-1", -1.0), c("-0.5", -0.5), c("0", 0.0), c("0.5", 0.5), c("1", 1.0)], When::Now),
];
