//! The PostFX effects left out on request, each off without its switch
//! (`larp-gpu`'s `postfx` holds them): the composite's vignette
//! (`LARP_NO_VIGNETTE=1`), its whole-screen overlay
//! (`LARP_NO_SCREEN_OVERLAY=1`) and the screen gradient behind the dark
//! edges (`LARP_NO_SCREEN_GRADIENT=1`). Ported from VIda
//! (`victory-shader`'s `emit`; the vignette and overlay from the user's
//! VIctory-MTrv0-Ultra build, 2026-11-29, the gradient after ZiZc3's
//! VI-Patch "No Dark Edges"). Also depth of field (`LARP_NO_DOF=1`): the
//! circle of confusion each depth of field program works out is made 0.
//!
//! The console code is patched before translation, and only where a program
//! has exactly the shape looked for; any other is left as it is. The patches
//! go in as [`NativeProgram::patched_code`] makes the code the translation
//! reads: the program's own code stays as stored, so the rules by hash that
//! key on it ([`super::by_hash`]) still find it.

use super::Container;
use crate::dxbc::FourCC;
use crate::gfx10::{self, Fields, Operand};
use crate::native::{HwStage, NativeProgram};

/// Which effects a translation leaves out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Strips {
    pub vignette: bool,
    pub overlay: bool,
    pub gradient: bool,
    pub dof: bool,
    pub haze: bool,
    pub scatter: bool,
    pub bloom: bool,
    pub fringe: bool,
}

impl Strips {
    pub fn any(self) -> bool {
        self != Strips::default()
    }
}

thread_local! {
    /// What this thread's translations leave out.
    static STRIPS: std::cell::Cell<Strips> = const { std::cell::Cell::new(Strips { vignette: false, overlay: false, gradient: false, dof: false, haze: false, scatter: false, bloom: false, fringe: false }) };
}

/// `s_cbranch_scc1 +83` and the `s_branch +83` that replaces it.
const GUARD: u32 = 0xbf85_0053;
const ALWAYS: u32 = 0xbf82_0053;

/// Runs `f` with `strips` left out of what it translates.
pub fn with_postfx_strips<R>(strips: Strips, f: impl FnOnce() -> R) -> R {
    let before = STRIPS.replace(strips);
    let out = f();
    STRIPS.set(before);
    out
}

/// The vignette's guard (`PS_Composite*` and `PS_LateComposite` share an
/// inline `ApplyVignette` block behind one constant): `s_buffer_load_dwordx4 s[d:d+3], _, 544` ; `s_waitcnt` ;
/// `s_cmp_eq_u32 s[d+3], 0` ; `s_cbranch_scc1 +83`. The branch's byte offset.
fn vignette_branch(native: &NativeProgram) -> Option<(usize, u32)> {
    if native.stage != HwStage::Ps {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    insns.windows(4).find_map(|w| {
        let [load, wait, cmp, branch] = w else {
            return None;
        };
        if load.name() != Some("s_buffer_load_dwordx4")
            || wait.name() != Some("s_waitcnt")
            || cmp.name() != Some("s_cmp_eq_u32")
            || branch.name() != Some("s_cbranch_scc1")
            || branch.words.first().copied() != Some(GUARD)
        {
            return None;
        }
        let Fields::Smem {
            data: Some(Operand::Scalar { code: d, dwords: 4 }),
            offset: 544,
            ..
        } = load.fields(native.wave64)
        else {
            return None;
        };
        let Fields::Sop { src, .. } = cmp.fields(native.wave64) else {
            return None;
        };
        let weight = [
            Operand::Scalar {
                code: d.saturating_add(3),
                dwords: 1,
            },
            Operand::Const(128),
        ];
        (src.as_slice() == weight).then_some((branch.offset, ALWAYS))
    })
}

/// The PostFX composite's screen overlay (`LARP_NO_SCREEN_OVERLAY=1`): in
/// `PS_Composite_97148495`, after the night tint, a whole-screen texture is
/// sampled at the pixel's place (its window from the constants at 1168,
/// 0x490) and blended over the colour by the weight at 1164 (0x48c), whose
/// dword it loads with the three before it at 1152 (0x480):
/// `s_buffer_load_dwordx4 s[d:d+3], _, offset=1152` ... `s_cmp_eq_u32
/// s[d+3], 0` ... `s_cbranch_scc1` over the blend. Returns the branch's byte
/// offset and an unconditional `s_branch` to the same place, so the blend
/// is always left out (as when the title's weight is 0). Between the compare
/// and the branch only vector instructions and waits may come (nothing else
/// writes SCC).
fn find_postfx_overlay_branch(native: &NativeProgram) -> Option<(usize, u32)> {
    if native.stage != HwStage::Ps {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    let load = insns.iter().position(|i| {
        i.name() == Some("s_buffer_load_dwordx4")
            && matches!(
                i.fields(native.wave64),
                Fields::Smem {
                    data: Some(Operand::Scalar { dwords: 4, .. }),
                    offset: 1152,
                    ..
                }
            )
    })?;
    let Fields::Smem {
        data: Some(Operand::Scalar { code: d, .. }),
        ..
    } = insns[load].fields(native.wave64)
    else {
        return None;
    };
    let weight = [
        Operand::Scalar {
            code: d.saturating_add(3),
            dwords: 1,
        },
        Operand::Const(128),
    ];
    let cmp = load
        + insns[load..].iter().position(|i| {
            i.name() == Some("s_cmp_eq_u32") && matches!(i.fields(native.wave64), Fields::Sop { ref src, .. } if src.as_slice() == weight)
        })?;
    for i in &insns[cmp + 1..] {
        match i.name() {
            Some("s_cbranch_scc1") => {
                let word = *i.words.first()?;
                return Some((i.offset, 0xbf82_0000 | (word & 0xffff)));
            }
            Some(name) if name.starts_with("v_") || name == "s_waitcnt" || name == "s_nop" => {}
            _ => return None,
        }
    }
    None
}

/// The PostFX composite's screen gradient (`LARP_NO_SCREEN_GRADIENT=1`,
/// the timecycle's `postfx_grad_*`: at night its top is multiplied by 0.1
/// and its bottom by 0.3, with a part the card works out from the picture;
/// the "dark edges" VI-Patch takes away on the PS5). In
/// `PS_Composite*_97148495` a colour from top to bottom (constants from
/// 0x290, sixteen dwords; lerps on the pixel's height, `v_fmac_f32 g, x,
/// v5`) and one from left to right (from 0x2d0; lerps on its width, `...,
/// v4`) are made at the pixel's place, and before the first
/// `s_cbranch_scc1` after the second load the scene's colour is multiplied
/// by both, a channel at a time, in six one-word `v_mul_legacy_f32` (in a
/// row in some variants, among other instructions in others): `a = gv * c`
/// (`gv` last written by a lerp on v5, `c` not) and `a' = a * gh` (`a` last
/// written by one of those, `gh` by a lerp on v4). Returns the six
/// instructions' byte offsets and their replacements, the same multiplies
/// by 1.0 (`a = 1.0 * c`, `a' = 1.0 * a`), so the colour goes on unchanged.
/// Anything else (not three of each, a product taken twice) is left alone.
fn find_postfx_gradient_muls(native: &NativeProgram) -> Option<[(usize, u32); 6]> {
    if native.stage != HwStage::Ps {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    let load16 = |i: &gfx10::Instruction, at: i32| {
        i.name() == Some("s_buffer_load_dwordx16")
            && matches!(i.fields(native.wave64), Fields::Smem { data: Some(Operand::Scalar { dwords: 16, .. }), offset, .. } if offset == at)
    };
    let start = insns.iter().position(|i| load16(i, 0x290))?;
    let horizontal = start + insns[start..].iter().position(|i| load16(i, 0x2d0))?;
    let end = horizontal
        + insns[horizontal..]
            .iter()
            .position(|i| i.name() == Some("s_cbranch_scc1"))?;
    let last_writer = |k: usize, r: u32| (start..k).rev().find(|&j| writes_vgpr(&insns[j], r));
    let lerp_on = |k: usize, r: u32, uv: u32| {
        last_writer(k, r).is_some_and(|j| matches!(insns[j].words.as_slice(), &[w] if w >> 25 == 0x2b && (w >> 9) & 0xff == uv))
    };
    // (vdst, vsrc1, src0 as a VGPR) of a one-word VOP2 v_mul_legacy_f32.
    let mul = |i: &gfx10::Instruction| -> Option<(u32, u32, u32)> {
        let &[w] = i.words.as_slice() else {
            return None;
        };
        let src0 = w & 0x1ff;
        (i.name() == Some("v_mul_legacy_f32") && w >> 25 == 0x07 && src0 >= 256)
            .then(|| ((w >> 17) & 0xff, (w >> 9) & 0xff, src0 - 256))
    };
    let mut firsts: Vec<(usize, u32, u32)> = Vec::new();
    let mut seconds: Vec<(usize, u32, u32, usize)> = Vec::new();
    for k in horizontal..end {
        let Some((d, s1, s0)) = mul(&insns[k]) else {
            continue;
        };
        let pair = [(s0, s1), (s1, s0)];
        if let Some(&(_, c)) = pair
            .iter()
            .find(|&&(g, c)| lerp_on(k, g, 5) && !lerp_on(k, c, 5))
        {
            firsts.push((k, d, c));
        } else if let Some((a, j)) = pair.iter().find_map(|&(a, h)| {
            let j = last_writer(k, a)?;
            (lerp_on(k, h, 4) && firsts.iter().any(|f| f.0 == j)).then_some((a, j))
        }) {
            seconds.push((k, d, a, j));
        }
    }
    if firsts.len() != 3 || seconds.len() != 3 {
        return None;
    }
    let mut paired: Vec<usize> = seconds.iter().map(|s| s.3).collect();
    paired.sort_unstable();
    paired.dedup();
    if paired.len() != 3 {
        return None;
    }
    const ONE: u32 = 0xf2; // the inline constant 1.0
    let op = |vdst: u32, vsrc1: u32| 0x0e00_0000 | (vdst << 17) | (vsrc1 << 9) | ONE;
    let mut out = [(0, 0); 6];
    for (n, (k, d, src)) in firsts
        .iter()
        .copied()
        .chain(seconds.iter().map(|&(k, d, a, _)| (k, d, a)))
        .enumerate()
    {
        out[n] = (insns[k].offset, op(d, src));
    }
    Some(out)
}

/// The local-exposure grid's copy of the screen gradient: the PostFX
/// composite picks its local exposure out of a bilateral grid by the
/// brightness of its colour after the gradient, and
/// `BilateralGrid:CS_ComputeLuminanceBilateralGrid_fd055897` builds that grid
/// from the scene multiplied by the same gradient (worked out again from the
/// same constants and lerped on the pixel's place). With the gradient taken
/// out of the composite alone the brightness looked up is not the one the
/// grid was built from: blocks of the grid's size, lighter or darker, show
/// wherever bright and dark meet (the sky at trees, poles, clouds and the
/// sun; seen 2026-11-30). So it is taken out here too: three
/// `v_mul_legacy_f32 a = g * c` (`c` last written by an image sample, `g` by
/// a one-word `v_fmac_f32` lerp on one register) and three `a' = a * h` (`a`
/// one of those products, `h` a lerp on another register) in the program,
/// made multiplies by 1.0 as in [`find_postfx_gradient_muls`]. Anything else
/// is left alone.
fn find_grid_gradient_muls(native: &NativeProgram) -> Option<[(usize, u32); 6]> {
    if native.stage != HwStage::Cs {
        return None;
    }
    let insns = gfx10::decode(&native.code).ok()?;
    let last_writer = |k: usize, r: u32| (0..k).rev().find(|&j| writes_vgpr(&insns[j], r));
    // The register a one-word `v_fmac_f32` that last wrote `r` lerps on.
    let lerp_on = |k: usize, r: u32| {
        last_writer(k, r).and_then(|j| match insns[j].words.as_slice() {
            &[w] if w >> 25 == 0x2b => Some((w >> 9) & 0xff),
            _ => None,
        })
    };
    let sampled = |k: usize, r: u32| {
        last_writer(k, r).is_some_and(|j| insns[j].words.first().is_some_and(|w| w >> 26 == 0x3c))
    };
    let mul = |i: &gfx10::Instruction| -> Option<(u32, u32, u32)> {
        let &[w] = i.words.as_slice() else {
            return None;
        };
        let src0 = w & 0x1ff;
        (i.name() == Some("v_mul_legacy_f32") && w >> 25 == 0x07 && src0 >= 256)
            .then(|| ((w >> 17) & 0xff, (w >> 9) & 0xff, src0 - 256))
    };
    // (index, vdst, colour, lerp register) and (index, vdst, product, its first's index, lerp register).
    let mut firsts: Vec<(usize, u32, u32, u32)> = Vec::new();
    let mut seconds: Vec<(usize, u32, u32, usize, u32)> = Vec::new();
    for k in 0..insns.len() {
        let Some((d, s1, s0)) = mul(&insns[k]) else {
            continue;
        };
        let pair = [(s0, s1), (s1, s0)];
        if let Some((c, x)) = pair
            .iter()
            .find_map(|&(g, c)| Some((c, lerp_on(k, g).filter(|_| sampled(k, c))?)))
        {
            firsts.push((k, d, c, x));
        } else if let Some((a, j, y)) = pair.iter().find_map(|&(a, h)| {
            let j = last_writer(k, a)?;
            firsts.iter().any(|f| f.0 == j).then_some(())?;
            Some((a, j, lerp_on(k, h)?))
        }) {
            seconds.push((k, d, a, j, y));
        }
    }
    if firsts.len() != 3 || seconds.len() != 3 {
        return None;
    }
    let (x, y) = (firsts[0].3, seconds[0].4);
    if x == y || firsts.iter().any(|f| f.3 != x) || seconds.iter().any(|s| s.4 != y) {
        return None;
    }
    let mut paired: Vec<usize> = seconds.iter().map(|s| s.3).collect();
    paired.sort_unstable();
    paired.dedup();
    if paired.len() != 3 {
        return None;
    }
    const ONE: u32 = 0xf2; // the inline constant 1.0
    let op = |vdst: u32, vsrc1: u32| 0x0e00_0000 | (vdst << 17) | (vsrc1 << 9) | ONE;
    let mut out = [(0, 0); 6];
    for (n, (k, d, src)) in firsts
        .iter()
        .map(|&(k, d, c, _)| (k, d, c))
        .chain(seconds.iter().map(|&(k, d, a, _, _)| (k, d, a)))
        .enumerate()
    {
        out[n] = (insns[k].offset, op(d, src));
    }
    Some(out)
}

/// Whether `i` may write VGPR `r` (by encoding; memory loads counted as
/// writing four registers, so that a doubt never makes a match).
fn writes_vgpr(i: &gfx10::Instruction, r: u32) -> bool {
    let Some(&w) = i.words.first() else {
        return false;
    };
    let w1 = i.words.get(1).copied().unwrap_or(0);
    let span = |base: u32, n: u32| (base..base + n).contains(&r);
    if w >> 31 == 0 {
        // VOP2, VOP1 (0x3f; v_readfirstlane writes an SGPR), VOPC (0x3e: VCC).
        return match w >> 25 {
            0x3e => false,
            0x3f => (w >> 9) & 0xff != 2 && (w >> 17) & 0xff == r,
            _ => (w >> 17) & 0xff == r,
        };
    }
    match w >> 26 {
        0x35 => (w >> 16) & 0x3ff >= 0x100 && w & 0xff == r, // VOP3 (compares write SGPRs)
        0x33 => w & 0xff == r,                               // VOP3P
        0x32 => (w >> 18) & 0xff == r,                       // VINTRP
        0x3c => span((w1 >> 8) & 0xff, ((w >> 8) & 0xf).count_ones().max(1)), // MIMG
        0x38 => span((w1 >> 8) & 0xff, 4),                   // MUBUF / MTBUF
        0x36 | 0x37 => span(w1 >> 24, 4),                    // DS, FLAT / GLOBAL
        _ => false,
    }
}

/// The gradient multiplies [`apply`] makes into multiplies by 1.0
/// in `native`: the composite's or the grid's.
fn gradient_muls(native: &NativeProgram) -> Option<[(usize, u32); 6]> {
    find_postfx_gradient_muls(native).or_else(|| find_grid_gradient_muls(native))
}

/// Depth of field (`LARP_NO_DOF=1`): the programs that need a pixel's
/// circle of confusion work it out inline and end with a clamp to 23 pixels,
/// `v_med3_f32 coc, x, low, 23.0`, `low` being -23.0 (`s_mov_b32 low, -23.0`
/// earlier) or, where one side only is wanted, 0. Each such clamp becomes
/// `v_mov_b32 coc, 0` and two `s_nop` (the same three dwords): everything is
/// in focus. The branches that skip the sum already give 0. Seen in
/// `PS_CopyColorAndCoC`, `PS_DownsampleColorAndCoC`, the tile
/// classifications, the `DOFAware` temporal resolves and some composites.
fn dof_clamps(native: &NativeProgram) -> Vec<(usize, u32)> {
    const MAX: u32 = 0x41b8_0000; // 23.0
    const MIN: u32 = 0xc1b8_0000; // -23.0
    const LITERAL: u32 = 0xff;
    const ZERO: u32 = 0x80; // the inline constant 0
    const NOP: u32 = 0xbf80_0000;
    if !matches!(native.stage, HwStage::Ps | HwStage::Cs) {
        return Vec::new();
    }
    let Ok(insns) = gfx10::decode(&native.code) else {
        return Vec::new();
    };
    let mut lows: Vec<u32> = Vec::new();
    let mut out = Vec::new();
    for i in &insns {
        match *i.words.as_slice() {
            // s_mov_b32 s<d>, -23.0
            [w, MIN] if w & 0xff80_ffff == 0xbe80_03ff => lows.push((w >> 16) & 0x7f),
            // v_med3_f32, no abs, clamp or output modifiers
            [w0, w1, MAX] if w0 >> 8 == 0x00d5_5700 && w1 >> 27 == 0 => {
                let (low, high) = ((w1 >> 9) & 0x1ff, (w1 >> 18) & 0x1ff);
                if high == LITERAL && (low == ZERO || lows.contains(&low)) {
                    let mov = 0x7e00_0200 | ((w0 & 0xff) << 17) | ZERO;
                    out.extend([(i.offset, mov), (i.offset + 4, NOP), (i.offset + 8, NOP)]);
                }
            }
            _ => {}
        }
    }
    out
}

/// Heat haze (`LARP_NO_HEAT_HAZE=1`), an experiment: `PS_HeatHazeDilate`
/// widens the haze mask by a few samples and ends by packing two pairs of
/// values to half floats, `v_cvt_pkrtz_f16_f32 a, ..` and `v_cvt_pkrtz_f16_f32
/// b, ..` (one word each, maybe after `s_nop`), and a compressed export to
/// target 0 of those two registers. Both packs become `v_mov_b32 a, 0` and
/// `v_mov_b32 b, 0`: the mask is empty, so nothing is distorted.
fn haze_mask_packs(native: &NativeProgram) -> Vec<(usize, u32)> {
    const ZERO: u32 = 0x80; // the inline constant 0
    if native.stage != HwStage::Ps {
        return Vec::new();
    }
    let Ok(insns) = gfx10::decode(&native.code) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (k, i) in insns.iter().enumerate() {
        let Fields::Exp { target: 0, src, compr: true, .. } = i.fields(native.wave64) else {
            continue;
        };
        let Some(packs) = k.checked_sub(2).map(|s| &insns[s..k]) else {
            continue;
        };
        let reg = |o: &Option<Operand>| match o {
            Some(Operand::Vector { reg, dwords: 1 }) => Some(u32::from(*reg)),
            _ => None,
        };
        let (Some(a), Some(b)) = (reg(&src[0]), reg(&src[2])) else {
            continue;
        };
        let dst_of = |p: &gfx10::Instruction| match p.words.as_slice() {
            &[w] if p.name() == Some("v_cvt_pkrtz_f16_f32") && w >> 25 == 0x2f => Some((w >> 17) & 0xff),
            _ => None,
        };
        if a != b && packs.iter().map(dst_of).collect::<Vec<_>>() == [Some(a), Some(b)] {
            for (p, r) in packs.iter().zip([a, b]) {
                out.push((p.offset, 0x7e00_0200 | (r << 17) | ZERO));
            }
        }
    }
    out
}

/// The haze variants of the in-scattering programs
/// (`LARP_NO_HAZE_SCATTER=1`), a blunt experiment: the compute program ends
/// at once (`s_endpgm` in place of its first dword), so what it would have
/// done to the picture is left out.
fn scatter_end(native: &NativeProgram) -> Option<(usize, u32)> {
    const ENDPGM: u32 = 0xbf81_0000;
    (native.stage == HwStage::Cs && native.code.len() >= 4).then_some((0, ENDPGM))
}

const SKIP: u32 = 0xbf80_0000; // s_nop 0

/// Bloom (`LARP_NO_BLOOM=1`), both ways the composite takes it in. The glow
/// around bright things is [`bloom_mix`]. A second picture, black in the
/// frames seen, is sampled at a place moved by noise and added to the scene
/// by the weight at 0x40 of its constants: `s_buffer_load_dwordx2 s[d:d+1], _, 0x40` and three one-word
/// `v_fmac_f32 colour, s[d], bloom`, a channel each. The three become
/// `s_nop`, so nothing is added. A program without exactly three is left.
fn bloom_adds(native: &NativeProgram) -> Vec<(usize, u32)> {
    if native.stage != HwStage::Ps {
        return Vec::new();
    }
    let Ok(insns) = gfx10::decode(&native.code) else {
        return Vec::new();
    };
    for (at, load) in insns.iter().enumerate() {
        if load.name() != Some("s_buffer_load_dwordx2") {
            continue;
        }
        let Fields::Smem { data: Some(Operand::Scalar { code: d, dwords: 2 }), offset: 0x40, .. } = load.fields(native.wave64) else {
            continue;
        };
        let adds: Vec<usize> = insns[at + 1..]
            .iter()
            .filter(|i| matches!(i.words.as_slice(), &[w] if w >> 25 == 0x2b && w & 0x1ff == u32::from(d)))
            .map(|i| i.offset)
            .collect();
        if adds.len() == 3 {
            let mix = bloom_mix(native, &insns);
            return adds.into_iter().map(|o| (o, SKIP)).chain(mix).collect();
        }
    }
    Vec::new()
}

/// The composite blends the scene toward the bloom picture: `colour +=
/// (bloom - colour) * w`, with `v_fma_f32 w, w, s[d+1], s[d]` (clamped) of
/// the two constants at 0x50. The weight becomes 0 (`v_mov_b32 w, 0` and
/// `s_nop`), so the scene stays as it is.
fn bloom_mix(native: &NativeProgram, insns: &[gfx10::Instruction]) -> Vec<(usize, u32)> {
    let weights = insns.iter().enumerate().find_map(|(at, load)| {
        if load.name() != Some("s_buffer_load_dwordx2") {
            return None;
        }
        let Fields::Smem { data: Some(Operand::Scalar { code: d, dwords: 2 }), offset: 0x50, .. } = load.fields(native.wave64) else {
            return None;
        };
        let d = u32::from(d);
        let found: Vec<(usize, u32)> = insns[at + 1..]
            .iter()
            .filter_map(|i| match i.words.as_slice() {
                &[a, b] if a & 0xffff_ff00 == 0xd54b_8000
                    && b & 0x1ff == 256 + (a & 0xff)
                    && (b >> 9) & 0x1ff == d + 1
                    && (b >> 18) & 0x1ff == d => Some((i.offset, a & 0xff)),
                _ => None,
            })
            .collect();
        (found.len() == 1).then(|| found[0])
    });
    weights.map_or_else(Vec::new, |(at, w)| vec![(at, 0x7e00_0280 | w << 17), (at + 4, SKIP)])
}

/// Chromatic aberration (`LARP_NO_CHROMATIC_ABERRATION=1`):
/// `PS_LensDistortionChromaticAberration` samples red and blue each at the
/// distorted place scaled once more, by `v_fma_f32 k, s[d+5], r2, s[d+4]` and
/// `v_fma_f32 k, s[d+7], r2, s[d+6]` of the sixteen constants at 0x40; green
/// is at the distorted place itself. Both scales become 1.0 (`v_mov_b32 k,
/// 1.0` and `s_nop`), so the three channels are sampled together and the
/// lens distortion stays.
fn fringe_scales(native: &NativeProgram) -> Vec<(usize, u32)> {
    const ONE: u32 = 0xf2; // the inline constant 1.0
    if native.stage != HwStage::Ps {
        return Vec::new();
    }
    let Ok(insns) = gfx10::decode(&native.code) else {
        return Vec::new();
    };
    let Some(d) = insns.iter().find_map(|i| match (i.name(), i.fields(native.wave64)) {
        (Some("s_buffer_load_dwordx16"), Fields::Smem { data: Some(Operand::Scalar { code, dwords: 16 }), offset: 0x40, .. }) => Some(u32::from(code)),
        _ => None,
    }) else {
        return Vec::new();
    };
    let scale = |scaled: u32, added: u32| {
        let mut found = insns.iter().filter(|i| {
            i.name() == Some("v_fma_f32")
                && matches!(i.words.as_slice(), &[_, w1] if w1 & 0x1ff == scaled && (w1 >> 18) & 0x1ff == added)
        });
        let one = found.next()?;
        found.next().is_none().then(|| (one.offset, 0x7e00_0200 | ((one.words[0] & 0xff) << 17) | ONE))
    };
    match (scale(d + 5, d + 4), scale(d + 7, d + 6)) {
        (Some(red), Some(blue)) => [red, blue].into_iter().flat_map(|(at, mov)| [(at, mov), (at + 4, SKIP)]).collect(),
        _ => Vec::new(),
    }
}

/// The five `*AberrativePrePass` programs split the colours by offsets that
/// are all a multiple of the constant at 0x30, and with it 0 they put out the
/// picture as it came. Loaded alone, the constant is made 0 where it is
/// loaded; loaded after the one at 0x2c, the product it goes into is.
fn aberration_strength(native: &NativeProgram) -> Vec<(usize, u32)> {
    if native.stage != HwStage::Ps {
        return Vec::new();
    }
    let Ok(insns) = gfx10::decode(&native.code) else {
        return Vec::new();
    };
    let load = |name: &str, at: i64, n: u8| {
        insns.iter().enumerate().find_map(|(index, i)| match (i.name(), i.fields(native.wave64)) {
            (Some(found), Fields::Smem { data: Some(Operand::Scalar { code, dwords }), offset, .. })
                if found == name && i64::from(offset) == at && dwords == n && i.words.len() == 2 =>
            {
                Some((index, i.offset, u32::from(code)))
            }
            _ => None,
        })
    };
    if let Some((_, at, d)) = load("s_buffer_load_dword", 0x30, 1) {
        return vec![(at, 0xbe80_0380 | d << 16), (at + 4, SKIP)]; // s_mov_b32 d, 0
    }
    let Some((index, _, d)) = load("s_buffer_load_dwordx2", 0x2c, 2) else {
        return Vec::new();
    };
    let strength = d + 1;
    let mov = |vdst: u32| 0x7e00_0280 | vdst << 17; // v_mov_b32 vdst, 0
    insns[index + 1..]
        .iter()
        .filter(|i| i.name() == Some("v_mul_legacy_f32"))
        .find_map(|i| match *i.words.as_slice() {
            [w] if w & 0x1ff == strength => Some(vec![(i.offset, mov((w >> 17) & 0xff))]),
            [a, w] if a >> 26 == 0x35 && (w & 0x1ff == strength || (w >> 9) & 0x1ff == strength) => {
                Some(vec![(i.offset, mov(a & 0xff)), (i.offset + 4, SKIP)])
            }
            _ => None,
        })
        .unwrap_or_default()
}

/// The two other `PS_LensDistortion` programs that split the colours distort
/// the place a second time, each `v_fma_f32 k, ?, r2, 1.0`, and sample other
/// channels there. The second scale becomes 1.0, so every sample is at the
/// first distortion's place and the lens distortion stays.
fn second_distortion(native: &NativeProgram) -> Vec<(usize, u32)> {
    const ONE: u32 = 0xf2; // the inline constant 1.0
    if native.stage != HwStage::Ps {
        return Vec::new();
    }
    let Ok(insns) = gfx10::decode(&native.code) else {
        return Vec::new();
    };
    if insns.iter().filter(|i| i.name().is_some_and(|n| n.starts_with("image_sample"))).count() < 3 {
        return Vec::new();
    }
    let scales: Vec<_> = insns
        .iter()
        .filter(|i| i.name() == Some("v_fma_f32") && matches!(i.words.as_slice(), &[_, w1] if (w1 >> 18) & 0x1ff == ONE))
        .collect();
    match scales.as_slice() {
        [_, second] => vec![(second.offset, 0x7e00_0200 | ((second.words[0] & 0xff) << 17) | ONE), (second.offset + 4, SKIP)],
        _ => Vec::new(),
    }
}

/// What `strips.fringe` changes in `native`, whichever of the programs it is.
fn fringe_patches(native: &NativeProgram) -> Vec<(usize, u32)> {
    let scales = fringe_scales(native);
    if !scales.is_empty() {
        return scales;
    }
    let strength = aberration_strength(native);
    if strength.is_empty() { second_distortion(native) } else { strength }
}

/// Every word `strips` changes in `native`: byte offset and replacement.
/// All are found in the program as it was.
fn patches(native: &NativeProgram, strips: Strips) -> Vec<(usize, u32)> {
    let mut out = Vec::new();
    if strips.vignette {
        out.extend(vignette_branch(native));
    }
    if strips.overlay {
        out.extend(find_postfx_overlay_branch(native));
    }
    if strips.gradient {
        out.extend(gradient_muls(native).into_iter().flatten());
    }
    if strips.dof {
        out.extend(dof_clamps(native));
    }
    if strips.haze {
        out.extend(haze_mask_packs(native));
    }
    if strips.scatter {
        out.extend(scatter_end(native));
    }
    if strips.bloom {
        out.extend(bloom_adds(native));
    }
    if strips.fringe {
        out.extend(fringe_patches(native));
    }
    out
}

/// Puts what [`with_postfx_strips`] asks into `code`, a copy of `native`'s
/// code; the places are found in the program as stored.
pub(crate) fn apply(native: &NativeProgram, code: &mut [u8]) {
    for (at, word) in patches(native, STRIPS.get()) {
        code[at..at + 4].copy_from_slice(&word.to_le_bytes());
    }
}

/// Which of `asked` change something in the program of `container`: the
/// composite's, or for the gradient also the local-exposure grid's compute
/// program that carries a copy of it.
pub fn postfx_strips_for(container: &[u8], asked: Strips) -> Strips {
    const GRID: &[u8] = b"ComputeLuminanceBilateralGrid";
    let none = Strips::default();
    if !asked.any() {
        return none;
    }
    // (cheap tests first: this is asked of every shader while a switch is on)
    let composite = container.len() <= 16_384 && container.windows(9).any(|w| w == b"Composite");
    let grid = asked.gradient
        && container.len() <= 65_536
        && container.windows(GRID.len()).any(|w| w == GRID);
    // (the names of the programs that work out a circle of confusion)
    const DOF: [&[u8]; 5] = [
        b"CoC",
        b"DOF",
        b"Composite",
        b"TileDownsample",
        b"Downsample8x8",
    ];
    let dof = asked.dof
        && container.len() <= 16_384
        && DOF
            .iter()
            .any(|n| container.windows(n.len()).any(|w| w == *n));
    let haze = asked.haze && container.len() <= 16_384 && container.windows(14).any(|w| w == b"PS_HeatHazeDil");
    const SCATTER: &[u8] = b"ApplyDiffusionInScattering";
    let scatter = asked.scatter
        && container.len() <= 16_384
        && container.windows(SCATTER.len()).any(|w| w == SCATTER);
    const FRINGE: [&[u8]; 3] = [b"ChromaticAberration", b"AberrativePrePass", b"LensDistortion"];
    let fringe = asked.fringe
        && container.len() <= 16_384
        && FRINGE.iter().any(|n| container.windows(n.len()).any(|w| w == *n));
    let bloom = asked.bloom && composite;
    if !composite && !grid && !dof && !haze && !scatter && !fringe {
        return none;
    }
    let Ok(c) = Container::parse(container) else {
        return none;
    };
    let Some(dxil) = c.part(FourCC::DXIL) else {
        return none;
    };
    let Ok(programs) = crate::native_programs(dxil.data) else {
        return none;
    };
    let has = |find: &dyn Fn(&NativeProgram) -> bool| programs.iter().any(find);
    Strips {
        vignette: asked.vignette && composite && has(&|p| vignette_branch(p).is_some()),
        overlay: asked.overlay && composite && has(&|p| find_postfx_overlay_branch(p).is_some()),
        gradient: asked.gradient
            && has(&|p| {
                composite && find_postfx_gradient_muls(p).is_some()
                    || grid && find_grid_gradient_muls(p).is_some()
            }),
        dof: dof && has(&|p| !dof_clamps(p).is_empty()),
        haze: haze && has(&|p| !haze_mask_packs(p).is_empty()),
        scatter: scatter && has(&|p| scatter_end(p).is_some()),
        bloom: bloom && has(&|p| !bloom_adds(p).is_empty()),
        fringe: fringe && has(&|p| !fringe_patches(p).is_empty()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Hand-written programs of the shapes looked for.
    const ENDPGM: u32 = 0xbf81_0000;
    const NOP: u32 = 0xbf80_0000;
    const WAIT: u32 = 0xbf8c_0000;
    const SCC1: u32 = 0xbf85_0000;
    const VIGNETTE: Strips = Strips {
        vignette: true,
        overlay: false,
        gradient: false,
        dof: false,
        haze: false,
        scatter: false,
        bloom: false,
        fringe: false,
    };
    const OVERLAY: Strips = Strips {
        vignette: false,
        overlay: true,
        gradient: false,
        dof: false,
        haze: false,
        scatter: false,
        bloom: false,
        fringe: false,
    };
    const GRADIENT: Strips = Strips {
        vignette: false,
        overlay: false,
        gradient: true,
        dof: false,
        haze: false,
        scatter: false,
        bloom: false,
        fringe: false,
    };
    const DOF: Strips = Strips {
        vignette: false,
        overlay: false,
        gradient: false,
        dof: true,
        haze: false,
        scatter: false,
        bloom: false,
        fringe: false,
    };

    /// A prepass's colour split is made 0 wherever its strength is loaded.
    /// The words are the radial and the Gaussian prepass's.
    #[test]
    fn fringe_zeroes_the_prepass_strength() {
        let fringe = Strips { fringe: true, ..Strips::default() };
        let alone = [0xf420_0502, 0xfa00_0030, 0xbf81_0000]; // s_buffer_load_dword s20, s[4:7], 0x30
        assert_eq!(patches(&program(HwStage::Ps, &alone), fringe), [(0, 0xbe94_0380), (4, SKIP)]);
        let paired = [
            0xf424_0606, 0xfa00_002c, // s_buffer_load_dwordx2 s[24:25], s[12:15], 0x2c
            0xd507_0000, 0x0000_3210, // v_mul_legacy_f32 v0, s16, s25
            0xbf81_0000,
        ];
        assert_eq!(patches(&program(HwStage::Ps, &paired), fringe), [(8, 0x7e00_0280), (12, SKIP)]);
        assert!(patches(&program(HwStage::Cs, &alone), fringe).is_empty());
    }

    /// A lens distortion that splits the colours has its second distortion
    /// left out; the first stays.
    #[test]
    fn fringe_leaves_one_lens_distortion() {
        let sample = [0xf080_0708, 0x00c0_0006]; // image_sample v[0:2], v[6:7], s[0:7], s[24:27]
        let first = [0xd54b_0002, 0x03ca_0902]; // v_fma_f32 v2, v2, v4, 1.0
        let second = [0xd54b_0003, 0x03ca_1103]; // v_fma_f32 v3, v3, v8, 1.0
        let words: Vec<u32> = [first, sample, second, sample, sample, [0xbf81_0000, 0xbf80_0000]].concat();
        let found = patches(&program(HwStage::Ps, &words), Strips { fringe: true, ..Strips::default() });
        assert_eq!(found, [(16, 0x7e06_02f2), (20, SKIP)]);
    }

    /// Both of the composite's bloom reads go: the blend's weight is made 0
    /// and the three adds are skipped. The words are `PS_Composite`'s.
    #[test]
    fn bloom_leaves_the_blend_and_the_adds_out() {
        let words = [
            0xf424_041a, 0xfa00_0050, // s_buffer_load_dwordx2 s[16:17], s[52:55], 0x50
            0xd54b_800c, 0x0040_230c, // v_fma_f32 v12, v12, s17, s16 clamp
            0xf424_041a, 0xfa00_0040, // s_buffer_load_dwordx2 s[16:17], s[52:55], 0x40
            0x5626_1410, 0x5624_1610, 0x5600_1e10, // v_fmac_f32 colour, s16, bloom
            0xbf81_0000, // s_endpgm
        ];
        let p = program(HwStage::Ps, &words);
        let mut found = patches(&p, Strips { bloom: true, ..Strips::default() });
        found.sort_unstable();
        assert_eq!(found, [(8, 0x7e18_0280), (12, SKIP), (24, SKIP), (28, SKIP), (32, SKIP)]);
    }

    #[test]
    fn the_circle_of_confusion_clamps_become_zero() {
        // `s_mov_b32 s8, -23.0` ; `v_med3_f32 v1, v2, s8, 23.0` ;
        // `v_med3_f32 v7, v7, 0, 23.0` ; one from s9, which holds no -23.0.
        let words = [
            0xbe88_03ff,
            0xc1b8_0000,
            0xd557_0001,
            0x03fc_1102,
            0x41b8_0000,
            0xd557_0007,
            0x03fd_0107,
            0x41b8_0000,
            0xd557_0002,
            0x03fc_1302,
            0x41b8_0000,
            ENDPGM,
        ];
        let mut p = program(HwStage::Ps, &words);
        let found = patches(&p, DOF);
        assert_eq!(
            found,
            [
                (8, 0x7e02_0280),
                (12, NOP),
                (16, NOP),
                (20, 0x7e0e_0280),
                (24, NOP),
                (28, NOP)
            ]
        );
        assert!(patches(&p, VIGNETTE).is_empty());
        with_postfx_strips(DOF, || apply_to(&mut p));
        assert_eq!(names(&p, &[found[0], found[3]]), ["v_mov_b32"; 2]);
    }

    #[test]
    fn the_haze_mask_packs_become_zeroes() {
        // The ends of `PS_HeatHazeDilate`: two packs and the export of v0, v1.
        let words = [0x5e00_1503, 0x5e02_0909, 0xf800_1c0f, 0x0000_0100, ENDPGM];
        let mut p = program(HwStage::Ps, &words);
        let haze = Strips { haze: true, ..Strips::default() };
        assert_eq!(patches(&p, haze), [(0, 0x7e00_0280), (4, 0x7e02_0280)]);
        assert!(patches(&p, VIGNETTE).is_empty());
        with_postfx_strips(haze, || apply_to(&mut p));
        assert_eq!(names(&p, &[(0, 0), (4, 0)]), ["v_mov_b32"; 2]);
        // Packs that are not the export's own are left alone.
        let other = [0x5e04_1503, 0x5e02_0909, 0xf800_1c0f, 0x0000_0100, ENDPGM];
        assert!(patches(&program(HwStage::Ps, &other), haze).is_empty());
    }

    #[test]
    fn the_scattering_program_ends_at_once() {
        let words = [NOP, NOP, ENDPGM];
        let scatter = Strips { scatter: true, ..Strips::default() };
        assert_eq!(patches(&program(HwStage::Cs, &words), scatter), [(0, ENDPGM)]);
        assert!(patches(&program(HwStage::Ps, &words), scatter).is_empty());
    }

    fn program(stage: HwStage, words: &[u32]) -> NativeProgram {
        NativeProgram {
            stage,
            wave64: true,
            vgprs: 64,
            layout: Vec::new(),
            used: Vec::new(),
            io: Default::default(),
            code: words.iter().flat_map(|w| w.to_le_bytes()).collect(),
        }
    }

    /// `s_buffer_load_dwordx4` (op 10) or `x16` (op 12) into `s[sdata..]`.
    fn load(op: u32, sdata: u32, offset: u32) -> [u32; 2] {
        [0xf400_0000 | op << 18 | sdata << 6, 0xfa00_0000 | offset]
    }

    /// A guard: the load, the wait, `s_cmp_eq_u32 s11, 0`, a branch of
    /// `skip` dwords, and room for it to land in.
    fn guarded(offset: u32, skip: u32) -> NativeProgram {
        let mut words = load(10, 8, offset).to_vec();
        words.extend([WAIT, 0xbf06_800b, SCC1 | skip]);
        words.resize(words.len() + skip as usize, NOP);
        words.push(ENDPGM);
        program(HwStage::Ps, &words)
    }

    /// One-word VOP2 with a VGPR `src0`: `v_mul_legacy_f32` 7, `v_fmac_f32` 43.
    fn vop2(op: u32, vdst: u32, src0: u32, vsrc1: u32) -> u32 {
        op << 25 | vdst << 17 | vsrc1 << 9 | (256 + src0)
    }

    /// The composite's gradient: lerps on v5 into v10..13 and on v4 into
    /// v13..16, the colour v0..3 multiplied by both.
    fn composite() -> NativeProgram {
        let mut words = load(12, 16, 0x290).to_vec();
        words.extend(load(12, 32, 0x2d0));
        words.push(WAIT);
        for c in 0..3 {
            words.push(vop2(43, 10 + c, 20, 5));
            words.push(vop2(43, 13 + c, 21, 4));
        }
        for c in 0..3 {
            words.push(vop2(7, 30 + c, 10 + c, c));
            words.push(vop2(7, 33 + c, 30 + c, 13 + c));
        }
        words.extend([SCC1, ENDPGM]);
        program(HwStage::Ps, &words)
    }

    /// The grid's copy: the colour sampled into v0..3 (`image_sample`),
    /// lerps on v40 and v41.
    fn grid() -> NativeProgram {
        let mut words = vec![0xf080_0708, 0x0000_0008, WAIT];
        for c in 0..3 {
            words.push(vop2(43, 10 + c, 20, 40));
            words.push(vop2(43, 13 + c, 21, 41));
        }
        for c in 0..3 {
            words.push(vop2(7, 30 + c, 10 + c, c));
            words.push(vop2(7, 33 + c, 30 + c, 13 + c));
        }
        words.push(ENDPGM);
        program(HwStage::Cs, &words)
    }

    /// `p`'s code as [`apply`] leaves it.
    fn apply_to(p: &mut NativeProgram) {
        let mut code = p.code.clone();
        apply(p, &mut code);
        p.code = code;
    }

    fn names(p: &NativeProgram, at: &[(usize, u32)]) -> Vec<&'static str> {
        let insns = gfx10::decode(&p.code).unwrap();
        at.iter()
            .map(|&(a, _)| {
                insns
                    .iter()
                    .find(|i| i.offset == a)
                    .unwrap()
                    .name()
                    .unwrap()
            })
            .collect()
    }

    #[test]
    fn the_vignette_guard_becomes_a_branch_only_when_asked() {
        let mut p = guarded(544, 83);
        let original = p.code.clone();
        apply_to(&mut p);
        with_postfx_strips(OVERLAY, || apply_to(&mut p));
        assert_eq!(p.code, original);
        with_postfx_strips(VIGNETTE, || apply_to(&mut p));
        assert_eq!(p.code[16..20], ALWAYS.to_le_bytes());
        assert_eq!(p.code[..16], original[..16]);
        assert_eq!(p.code[20..], original[20..]);
        assert_eq!(gfx10::decode(&p.code).unwrap()[3].name(), Some("s_branch"));
        assert!(patches(&guarded(540, 83), VIGNETTE).is_empty());
    }

    #[test]
    fn the_translation_reads_the_patched_code_and_the_stored_code_stays() {
        let p = guarded(544, 83);
        let stored = p.code.clone();
        assert_eq!(p.patched_code(), stored);
        let patched = with_postfx_strips(VIGNETTE, || p.patched_code());
        assert_eq!(patched[16..20], ALWAYS.to_le_bytes());
        assert_eq!(p.code, stored);
        assert_eq!(p.patched_code(), stored);
    }

    #[test]
    fn the_overlay_blend_is_branched_over() {
        let p = guarded(1152, 7);
        assert_eq!(patches(&p, OVERLAY), [(16, 0xbf82_0007)]);
        assert!(patches(&p, VIGNETTE).is_empty());
        assert!(patches(&guarded(1156, 7), OVERLAY).is_empty());
    }

    #[test]
    fn the_gradient_multiplies_become_multiplies_by_one() {
        for mut p in [composite(), grid()] {
            let found = patches(&p, GRADIENT);
            assert_eq!(found.len(), 6);
            assert_eq!(names(&p, &found), ["v_mul_legacy_f32"; 6]);
            // src0 is the inline 1.0, vsrc1 what was multiplied.
            assert!(found.iter().all(|&(_, w)| w & 0x1ff == 0xf2));
            let sources: Vec<u32> = found.iter().map(|&(_, w)| (w >> 9) & 0xff).collect();
            assert_eq!(sources, [0, 1, 2, 30, 31, 32]);
            with_postfx_strips(GRADIENT, || apply_to(&mut p));
            assert_eq!(names(&p, &found), ["v_mul_legacy_f32"; 6]);
        }
    }

    #[test]
    fn a_gradient_short_of_three_channels_is_left_alone() {
        let mut p = grid();
        // The last multiply becomes `s_nop`.
        let last = p.code.len() - 8;
        p.code[last..last + 4].copy_from_slice(&NOP.to_le_bytes());
        assert!(patches(&p, GRADIENT).is_empty());
    }

    #[test]
    fn nothing_is_stripped_from_what_is_no_container() {
        let all = Strips {
            vignette: true,
            overlay: true,
            gradient: true,
            dof: true,
            haze: false,
            scatter: false,
            ..Strips::default()
        };
        assert_eq!(postfx_strips_for(b"Composite", all), Strips::default());
        assert_eq!(
            postfx_strips_for(b"ComputeLuminanceBilateralGrid", all),
            Strips::default()
        );
    }
}
