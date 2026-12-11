//! Colour lookup tables (`.cube` files) and the LOG-C3 view: the F10
//! menu's COLOR LUT row. The files are in `luts` beside the program; a file's
//! name says which workflow it belongs to ([`Kind`]):
//!
//! - `name.log.cube`: takes ARRI LogC3 (EI 800, ARRI Wide Gamut 3) of the
//!   scene's light before the title's tone curve, gives the picture to show
//!   (Rec.709, sRGB-encoded).
//! - `name.raw.cube`: takes the scene's light before the tone curve as plain
//!   sRGB, clipped at white.
//! - any other `name.cube`: takes and gives the picture as shown.
//!
//! RAW and LOG work with HDR on only: they are made where the title makes its
//! output table (`crate::lut_out`), so nothing is lost to the tone curve first.
//! The others go on the finished picture (`crate::postfx`; `crate::planes` with HDR on).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

/// The largest grid a file may have, and the largest file read.
const MOST_SIZE: u32 = 129;
const MOST_BYTES: u64 = 128 << 20;

/// The views without a file, first among the menu's choices.
const VIEWS: [(&str, Kind); 1] = [("log-c3", Kind::Log)];

/// The files written beside the program when they are not there: the README
/// and the HDR look that ships with it.
const README_FILE: &str = "README.txt";
const SHIPPED: [(&str, &[u8]); 1] = [("agx-hdr1000.log.pq.cube", include_bytes!("../assets/luts/agx-hdr1000.log.pq.cube"))];

/// The colour maths of a table on a picture, in front of the shaders that apply
/// one (`crate::postfx`, `crate::planes`, `crate::lut_out`).
macro_rules! hlsl {
    () => {
        r#"
float3 lut_srgb_decode(float3 v) {
    return v <= 0.04045 ? v / 12.92 : pow(abs((v + 0.055) / 1.055), 2.4);
}
float3 lut_srgb_encode(float3 v) {
    return v <= 0.0031308 ? v * 12.92 : 1.055 * pow(abs(v), 1.0 / 2.4) - 0.055;
}
// The table at a colour, trilinear, its corners at the texels' centres.
float3 lut_at(Texture3D<float4> t, SamplerState s, float3 v, float size, float3 low, float3 scale) {
    float3 at = saturate((v - low) * scale);
    return t.SampleLevel(s, at * ((size - 1.0) / size) + 0.5 / size, 0).rgb;
}
// `light` is linear BT.709, 1 the picture's white. Above white the table sees
// the colour brought down to white, and what it changed is scaled back:
// highlights keep their brightness, and a table that changes nothing gives the
// picture back.
float3 lut_on_light(Texture3D<float4> t, SamplerState s, float3 light, float size, float3 low, float3 scale) {
    float above = max(1.0, max(light.r, max(light.g, light.b)));
    float3 within = light / above;
    float3 seen = saturate(within);
    float3 shown = lut_at(t, s, lut_srgb_encode(seen), size, low, scale);
    return (within + (lut_srgb_decode(shown) - seen)) * above;
}
"#
    };
}
pub(crate) use hlsl;

/// ARRI LogC3 at EI 800 (ARRI's published constants).
const CUT: f32 = 0.010_591;
const A: f32 = 5.555_556;
const B: f32 = 0.052_272;
const C: f32 = 0.247_190;
const D: f32 = 0.385_537;
const E: f32 = 5.367_655;
const F: f32 = 0.092_809;

pub fn log_encode(linear: f32) -> f32 {
    if linear > CUT { C * (A * linear + B).log10() + D } else { E * linear + F }
}

pub fn log_decode(log: f32) -> f32 {
    if log > E * CUT + F { (10f32.powf((log - D) / C) - B) / A } else { (log - F) / E }
}

/// Linear BT.709 to linear ARRI Wide Gamut 3 (both D65), and back.
pub(crate) const TO_WIDE: [[f32; 3]; 3] =
    [[0.631321, 0.270800, 0.097879], [0.036820, 0.793038, 0.170142], [0.017370, 0.148789, 0.833841]];
#[cfg(test)]
pub(crate) const FROM_WIDE: [[f32; 3]; 3] =
    [[1.617523, -0.537283, -0.080240], [-0.070572, 1.334611, -0.264039], [-0.021102, -0.226954, 1.248056]];

/// DaVinci Intermediate, Resolve's working log.
pub fn di_encode(linear: f32) -> f32 {
    if linear > 0.002_624_09 { ((linear + 0.0075).log2() + 7.0) * 0.073_292_48 } else { linear * 10.444_269 }
}

pub fn di_decode(log: f32) -> f32 {
    if log > 0.027_406_68 { (log / 0.073_292_48 - 7.0).exp2() - 0.0075 } else { log / 10.444_269 }
}

/// DaVinci Wide Gamut (D65) to linear BT.709.
/// Linear BT.2020 to linear BT.709.
pub(crate) const FROM_2020: [[f32; 3]; 3] =
    [[1.660_491, -0.587_641, -0.072_850], [-0.124_550, 1.132_900, -0.008_349], [-0.018_151, -0.100_579, 1.118_730]];

pub(crate) const FROM_DWG: [[f32; 3]; 3] =
    [[1.898_614_9, -0.792_176_2, -0.106_438_7], [-0.168_948_8, 1.488_975_8, -0.320_027], [-0.121_539_2, -0.315_675_9, 1.437_215]];

#[cfg(test)]
fn turned(m: &[[f32; 3]; 3], v: [f32; 3]) -> [f32; 3] {
    m.map(|row| row[0] * v[0] + row[1] * v[1] + row[2] * v[2])
}

/// A parsed 3D table: `size`³ entries, red fastest.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Cube {
    pub(crate) size: u32,
    pub(crate) min: [f32; 3],
    pub(crate) max: [f32; 3],
    /// RGBA, 16-bit unsigned normalised.
    pub(crate) texels: Vec<[u16; 4]>,
}

pub(crate) fn parse(text: &str) -> Result<Cube, String> {
    let (mut size, mut min, mut max) = (0u32, [0.0f32; 3], [1.0f32; 3]);
    let mut texels = Vec::new();
    for (n, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        let mut words = line.split_ascii_whitespace();
        let Some(first) = words.next() else { continue };
        let bad = |what: &str| format!("line {}: {what}", n + 1);
        let mut numbers = |count: usize| -> Result<[f32; 3], String> {
            let mut out = [0.0; 3];
            for slot in out.iter_mut().take(count) {
                *slot = words
                    .next()
                    .and_then(|w| w.parse::<f32>().ok())
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| bad("not a number"))?;
            }
            Ok(out)
        };
        match first {
            "TITLE" => {}
            "LUT_1D_SIZE" => return Err("a 1D table: only 3D tables are taken".to_owned()),
            "LUT_3D_SIZE" => {
                size = words.next().and_then(|w| w.parse().ok()).ok_or_else(|| bad("no size"))?;
                if !(2..=MOST_SIZE).contains(&size) {
                    return Err(bad(&format!("size {size}: takes 2 to {MOST_SIZE}")));
                }
                texels.reserve((size * size * size) as usize);
            }
            "DOMAIN_MIN" => min = numbers(3)?,
            "DOMAIN_MAX" => max = numbers(3)?,
            "LUT_3D_INPUT_RANGE" => {
                let [low, high, _] = numbers(2)?;
                (min, max) = ([low; 3], [high; 3]);
            }
            _ => {
                if size == 0 {
                    return Err(bad("values before LUT_3D_SIZE"));
                }
                let mut rgba = [u16::MAX; 4];
                let [green, blue, _] = numbers(2)?;
                let red = first.parse::<f32>().ok().filter(|v| v.is_finite()).ok_or_else(|| bad("not a number"))?;
                for (slot, v) in rgba.iter_mut().zip([red, green, blue]) {
                    *slot = (v.clamp(0.0, 1.0) * f32::from(u16::MAX)).round() as u16;
                }
                if texels.len() >= (size * size * size) as usize {
                    return Err(bad("more values than the size has"));
                }
                texels.push(rgba);
            }
        }
    }
    let want = (size * size * size) as usize;
    if size == 0 || texels.len() != want {
        return Err(format!("{} values for size {size}", texels.len()));
    }
    if min.iter().zip(max).any(|(lo, hi)| hi - lo <= 0.0) {
        return Err("DOMAIN_MAX is not above DOMAIN_MIN".to_owned());
    }
    Ok(Cube { size, min, max, texels })
}

const README: &str = "Larper colour LUTs
==================

Pick one in game: F10, DISPLAY, COLOR LUT. It changes the 3D picture; the HUD and menus appear in SDR over it.
Put your own 3D .cube files in this folder. New files appear after a restart of the game; to reload a file you
edited, switch to another entry and back. The LOG, HDR, DI and RAW kinds need HDR OUTPUT on.

The look that ships with Larper
  agx-hdr1000.log.pq.cube    AgX for HDR, 1000 nits peak (from the PixelCore OCIO config's AgX HDR 1000 nits view).
                             It is in the menu as agx-hdr1000, before LOG-C3. Written again if you delete it.
A name in the menu leaves out a closing .log.pq.

The end of a file's name says which kind it is
  name.log.pq.cube
                  HDR LUT. Input: ARRI LogC3 (EI 800) / ARRI Wide Gamut 3. Output: HDR10, PQ in BT.2020, in
                  absolute nits (a Resolve export with output Rec.2100 ST2084 is this). Shown as it is, not
                  clipped to SDR, with a soft shoulder under the display's peak.
  name.log.cube   LOG. Input: ARRI LogC3, ARRI Wide Gamut 3. Output: Rec.709 / sRGB.
                  Camera LUTs made for LogC3 footage are this kind.
  name.di.cube    HDR. Input: ARRI LogC3 / ARRI Wide Gamut 3, as .log. Output: DaVinci Intermediate / DaVinci
                  Wide Gamut. Shown as the scene's light, 18% grey at 0.18, paper white as 1.0, with a soft
                  shoulder under the display's peak.
  name.raw.cube   RAW. Input: the scene before the game's tone curve, plain sRGB, clipped at white.
                  Output: sRGB.
  name.cube       The finished picture in, graded picture out.
A suffix Resolve adds (_2.2, _3.1) after the last word is ignored.

The built-in entry
  LOG-C3
          the LogC3 picture sent as its code values: the signal is the LogC3 code (as a PQ code, 10 bits),
          the screen looks high contrast, and an HDR screenshot holds the exact LogC3 values. Take frames
          to grade with this. In Resolve, with colour management off, the file is ARRI LogC3 / Wide Gamut 3.

Making your own HDR LUT
  1. COLOR LUT: LOG-C3, take an HDR screenshot: its pixels are the LogC3 code values themselves.
  2. In DaVinci Resolve (colour management off): a Color Space Transform from ARRI Wide Gamut 3 / ARRI LogC3 to
     DaVinci Wide Gamut / DaVinci Intermediate, grade, and a last one to Rec.2100 ST2084 (set to your display's
     peak nits). Generate the 3D LUT from the whole chain, 65 points.
  3. Name it mylook.log.pq.cube, copy it here, restart the game and pick it.

A screenshot has 8 or 10 bits, fewer than camera footage: push a grade of it gently. The LUT in game works from
the scene's own light and does not have that limit.
";

/// Writes the shipped files into `dir` where they are not there.
fn write_starters(dir: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let put = |name: &str, text: &dyn Fn() -> Vec<u8>| {
        let path = dir.join(name);
        if path.exists() { Ok(()) } else { std::fs::write(path, text()) }
    };
    for (name, bytes) in SHIPPED {
        put(name, &|| bytes.to_vec())?;
    }
    put(README_FILE, &|| README.as_bytes().to_vec())
}

/// The workflow a table belongs to (module comment).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Display,
    Raw,
    Log,
    /// Input ARRI LogC3 / ARRI Wide Gamut 3 as the others of its sort, output
    /// DaVinci Intermediate / DaVinci Wide Gamut: scene light, shown as HDR
    /// without being clipped.
    Di,
    /// Input ARRI LogC3 / ARRI Wide Gamut 3, output HDR10: PQ in BT.2020, in
    /// absolute nits. What an HDR LUT of a grading tool is.
    LogPq,
}

fn kind_of(name: &str) -> Kind {
    // The dotted parts that name an input say it: `look.log`, and
    // `look.log.cube_2.2` as Resolve names a file it adds a suffix to. With
    // `.pq` (or `.hdr`) beside `.log`, the table's output is HDR10 too.
    let name = name.to_ascii_lowercase();
    let mut hdr = false;
    let mut input = None;
    for part in name.rsplit('.') {
        // Resolve adds `_2.2` and the like after the last word.
        match part.split('_').next().unwrap_or(part) {
            "pq" | "hdr" | "st2084" => hdr = true,
            "raw" if input.is_none() => input = Some(Kind::Raw),
            "log" | "logc3" if input.is_none() => input = Some(Kind::Log),
            "di" | "dwg" | "davinci" if input.is_none() => input = Some(Kind::Di),
            _ => {}
        }
    }
    match input {
        Some(Kind::Log) if hdr => Kind::LogPq,
        Some(kind) => kind,
        None => Kind::Display,
    }
}

/// The names (file names without `.cube`) of the tables in `dir`, sorted;
/// ones the menu or the settings file cannot carry are left out and said.
fn names_in(dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .filter_map(|e| {
            let path = e.ok()?.path();
            if !path.extension()?.eq_ignore_ascii_case("cube") {
                return None;
            }
            let name = path.file_stem()?.to_str()?.to_owned();
            let ok = name.bytes().all(|b| (b' '..=b'~').contains(&b) && !b"=;#".contains(&b))
                && name.trim() == name
                && !["off", "default", "log-c3"].iter().any(|w| name.eq_ignore_ascii_case(w))
                && name.parse::<f64>().is_err();
            if !ok {
                tracing::warn!("colour LUTs: {name}.cube left out: rename it with plain letters, digits, spaces and dashes");
            }
            // Tables of the HDR picture itself, with no input named, are not
            // taken: as a finished-picture table they would be applied wrong.
            let hdr = [".pq", ".hdr"].iter().any(|end| name.to_ascii_lowercase().ends_with(end));
            (ok && (!hdr || kind_of(&name) != Kind::Display)).then_some(name)
        })
        .collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names
}

/// The folder of the tables: `luts` beside the program.
fn folder() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("luts"))
}

/// The menu's choices after OFF as (text, file name without `.cube`): the
/// shipped looks, then the built-in views, then the tables there are, looked
/// for once (the shipped files written first). The text of a table leaves out
/// the `.log.pq` of its name.
fn entries() -> &'static [(&'static str, &'static str)] {
    static ENTRIES: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    ENTRIES.get_or_init(|| {
        let views = || VIEWS.iter().map(|v| (v.0, v.0));
        let Some(dir) = folder() else { return views().collect() };
        if let Err(e) = write_starters(&dir) {
            tracing::warn!("colour LUTs: the shipped files not written into {}: {e}", dir.display());
        }
        let (shipped, others): (Vec<String>, Vec<String>) = names_in(&dir).into_iter().partition(|n| {
            SHIPPED.iter().any(|(file, _)| file.strip_suffix(".cube").is_some_and(|f| f.eq_ignore_ascii_case(n)))
        });
        let mut all: Vec<&'static str> = shipped.into_iter().map(|n| &*n.leak()).collect();
        let first = all.len();
        all.extend(others.into_iter().map(|n| &*n.leak()));
        let shown = |file: &'static str| {
            let text = file.len().checked_sub(".log.pq".len()).and_then(|at| {
                let (head, tail) = (file.get(..at)?, file.get(at..)?);
                (tail.eq_ignore_ascii_case(".log.pq") && !head.is_empty()).then_some(head)
            });
            // Two with one text keep their whole names.
            text.filter(|t| !all.iter().any(|o| o.eq_ignore_ascii_case(t))).unwrap_or(file)
        };
        let mut out: Vec<(&'static str, &'static str)> = all[..first].iter().map(|&f| (shown(f), f)).collect();
        out.extend(views());
        out.extend(all[first..].iter().map(|&f| (shown(f), f)));
        out
    })
}

pub fn names() -> &'static [&'static str] {
    static NAMES: OnceLock<Vec<&'static str>> = OnceLock::new();
    NAMES.get_or_init(|| entries().iter().map(|e| e.0).collect())
}

/// The table or view in use.
pub(crate) struct Loaded {
    pub(crate) cube: Cube,
    pub(crate) kind: Kind,
    /// A built-in view: the input is shown, `cube` unused.
    pub(crate) view: bool,
    /// Tells one load from another.
    pub(crate) load: u64,
}

static CURRENT: Mutex<Option<Arc<Loaded>>> = Mutex::new(None);
/// Why the table chosen is not in use, for the menu.
static FAILED: Mutex<String> = Mutex::new(String::new());
static LOADS: AtomicU64 = AtomicU64::new(0);

/// Whether the picture is sent as its own code values (`log-c3`, the
/// one built-in view): the signal to the display and to anything that
/// captures it is the LogC3 code of the scene, not its light, so a screenshot
/// holds the log picture exactly, for grading.
pub(crate) fn data() -> bool {
    current().is_some_and(|l| l.view)
}

/// A line for the menu; empty with nothing to say.
pub fn status() -> String {
    let failed = FAILED.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if !failed.is_empty() {
        return failed;
    }
    let Some(lut) = current() else { return String::new() };
    match (lut.kind, crate::hdr::hdr_active()) {
        (Kind::Raw | Kind::Log | Kind::Di | Kind::LogPq, false) => "NOT APPLIED: RAW AND LOG NEED HDR OUTPUT ON".to_owned(),
        (Kind::Raw | Kind::Log | Kind::Di | Kind::LogPq, true) if !crate::lut_out::replaced() => "WAITING FOR THE GAME'S COLOUR TABLE".to_owned(),
        _ => String::new(),
    }
}

pub(crate) fn current() -> Option<Arc<Loaded>> {
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn load(path: &Path) -> Result<Cube, String> {
    let bytes = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if bytes > MOST_BYTES {
        return Err(format!("{bytes} bytes: too large"));
    }
    parse(&std::fs::read_to_string(path).map_err(|e| e.to_string())?)
}

/// Uses [`names`]`()[n - 1]`, a file read now; 0: none. One that cannot be
/// read is said and leaves the picture as it is.
pub fn ask(n: usize) {
    let name = n.checked_sub(1).and_then(|i| entries().get(i)).map(|e| e.1);
    let mut failed = String::new();
    let loaded = name.and_then(|name| {
        let view = VIEWS.iter().find(|v| v.0 == name).map(|v| v.1);
        let cube = match view {
            Some(_) => Ok(Cube { size: 2, min: [0.0; 3], max: [1.0; 3], texels: vec![[0; 4]; 8] }),
            None => load(&folder()?.join(format!("{name}.cube"))),
        };
        match cube {
            Ok(cube) => {
                let kind = view.unwrap_or_else(|| kind_of(name));
                tracing::info!(name, ?kind, size = cube.size, "colour LUT in use");
                Some(Arc::new(Loaded { cube, kind, view: view.is_some(), load: LOADS.fetch_add(1, Relaxed) + 1 }))
            }
            Err(e) => {
                tracing::warn!("colour LUT {name}.cube not used: {e}");
                failed = format!("{name}.cube NOT USED: {e}").to_ascii_uppercase();
                None
            }
        }
    });
    *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = loaded;
    *FAILED.lock().unwrap_or_else(|e| e.into_inner()) = failed;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logc3_is_arris() {
        // ARRI's published code values for EI 800: black, 18% grey, and the
        // two halves meeting.
        assert!((log_encode(0.0) - 0.092_809).abs() < 1e-6);
        assert!((log_encode(0.18) - 0.391_007).abs() < 1e-4);
        assert!((log_encode(CUT) - (E * CUT + F)).abs() < 1e-4);
        for x in [0.0, 0.005, 0.0106, 0.18, 1.0, 8.0, 50.0] {
            assert!((log_decode(log_encode(x)) - x).abs() < 1e-4 * x.max(1.0), "{x}");
        }
    }

    #[test]
    fn the_wide_gamut_keeps_white_and_goes_back() {
        for row in TO_WIDE {
            assert!((row.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        }
        let c = [0.9, 0.1, 0.3];
        let back = turned(&FROM_WIDE, turned(&TO_WIDE, c));
        assert!(back.iter().zip(c).all(|(a, b)| (a - b).abs() < 1e-4), "{back:?}");
        // A pure primary is less saturated in the wider gamut.
        let red = turned(&TO_WIDE, [1.0, 0.0, 0.0]);
        assert!(red[0] < 0.7 && red[1] > 0.0 && red[2] > 0.0, "{red:?}");
    }

    #[test]
    fn davinci_intermediate_is_blackmagics() {
        assert!((di_encode(0.18) - 0.336).abs() < 1e-3, "18% grey");
        for x in [0.0, 0.001, 0.18, 1.0, 20.0] {
            assert!((di_decode(di_encode(x)) - x).abs() < 1e-4 * x.max(1.0), "{x}");
        }
        for row in FROM_DWG {
            assert!((row.iter().sum::<f32>() - 1.0).abs() < 1e-5, "white stays white");
        }
    }

    #[test]
    fn names_say_the_workflow() {
        let want = [("a", Kind::Display), ("a.raw", Kind::Raw), ("a.LOG", Kind::Log), ("a.logc3", Kind::Log), ("apfv1.log.cube_2.2", Kind::Log), ("grade.di.cube_2.2", Kind::Di), ("a.log.pq", Kind::LogPq), ("a.HDR.logc3", Kind::LogPq), ("a.pq", Kind::Display), ("a.raw.pq", Kind::Raw), ("apfHDR.log.pq_3.1", Kind::LogPq)];
        for (name, kind) in want {
            assert_eq!(kind_of(name), kind, "{name}");
        }
    }

    #[test]
    fn a_cube_is_read_red_fastest() {
        let text = "# c\nTITLE \"t\"\nLUT_3D_SIZE 2\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n\
                    0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n2.0 1 -1\n";
        let cube = parse(text).unwrap();
        assert_eq!((cube.size, cube.texels.len()), (2, 8));
        assert_eq!(cube.texels[1], [u16::MAX, 0, 0, u16::MAX]);
        assert_eq!(cube.texels[7], [u16::MAX, u16::MAX, 0, u16::MAX], "out of range is clamped");
    }

    #[test]
    fn bad_cubes_are_refused() {
        assert!(parse("LUT_1D_SIZE 2\n0\n1\n").is_err());
        assert!(parse("LUT_3D_SIZE 2\n0 0 0\n").is_err());
        assert!(parse("0 0 0\n").is_err());
        assert!(parse("LUT_3D_SIZE 999\n").is_err());
        assert!(parse("LUT_3D_SIZE 2\n0 0 nan\n").is_err());
    }

    #[test]
    fn the_shipped_files_are_read_back() {
        let dir = std::env::temp_dir().join(format!("larp-luts-{}", std::process::id()));
        write_starters(&dir).unwrap();
        std::fs::write(dir.join("a;b.cube"), "").unwrap();
        std::fs::write(dir.join("old.pq.cube"), "").unwrap();
        assert_eq!(names_in(&dir), ["agx-hdr1000.log.pq"]);
        for (name, _) in SHIPPED {
            let cube = load(&dir.join(name)).unwrap();
            assert_eq!(cube.size, 65, "{name}");
            // Black is dark, and both are HDR LUTs.
            assert!(cube.texels[0][1] < 3000, "{name}: {:?}", cube.texels[0]);
            assert_eq!(kind_of(name.strip_suffix(".cube").unwrap()), Kind::LogPq, "{name}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
