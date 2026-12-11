//! Two screen effects a player may leave out, by patches of the title's
//! code placed before it runs (the settings' `aim_vignette` and
//! `lens_flare`, `LARP_NO_AIM_VIGNETTE=1` and `LARP_NO_LENS_FLARE=1`;
//! `larp_hle::settings::patch_wanted`). Where they go is in the build's
//! hooks table (`larp_game::hooks::Effects`); another build is left alone.
//!
//! Both are found in the title's exposure and post-effect code, which
//! drives its effects as modifiers: `find(set, hash)` gives a modifier and
//! `apply(modifier, strength, -1)` queues it for the frame. Each patch reads
//! its switch's byte (`larp_hle::settings::patch_flag`) as it runs, so the
//! settings menu switches it at once.
//!
//! Aim vignette: the exposure code applies `SPOTMETER_aiming` and
//! `SPOTMETER_fast` (each a black vignette and a moved metering spot) with
//! a strength it loads from a variable. `apply` returns at once for a
//! strength below 0, so each load calls a stub that loads a `-1.0f` of the
//! image's read-only data while the effect is switched off.
//!
//! Lens flare: the call of performance mode's modifiers in the frame's
//! post-effect code is made to call a stub of machine code (written here,
//! placed by `larp_loader::call_code`) that makes the call, then, while the
//! effect is switched off, finds `PhotoMode_LensFlaresMin`
//! (`postfx_lens_flares_intensity` 0) and applies it at full strength.
//! The stubs hold the addresses of this run's image and of the switches;
//! nothing of ours is called from them.

use larp_game::hooks::{Code, Effects};
use larp_hle::settings::{patch_flag, patch_report};

use larp_game::settings::Startup;

/// Places the two patches in the image at `base`, if it is a build we have
/// them for; each does nothing until its switch is off, which may be at any
/// time. Call after the settings file is read (`larp_hle::settings::load`)
/// and before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    let both = [Startup::AimVignette, Startup::LensFlare];
    let Some(effects) = larp_game::hooks::hooks(blake3_hex).and_then(|h| h.effects.as_ref()) else {
        for which in both {
            say(which, Err("not for this build of the title".to_owned()));
        }
        return;
    };
    for which in both {
        let done = match which {
            Startup::AimVignette => aim_vignette(effects, base),
            _ => lens_flare(effects, base),
        };
        say(which, done);
    }
}

fn say(which: Startup, done: Result<(), String>) {
    let what = match which {
        Startup::AimVignette => "the aim and speed vignette's switch",
        _ => "the lens flare's switch",
    };
    match done {
        Ok(()) => {
            println!("title patch    {what}");
            patch_report(which, "patched");
        }
        Err(why) => {
            println!("title patch    {what}: left out, {why}");
            patch_report(which, format!("not patched: {why}"));
        }
    }
}

/// The title's bytes at `base + rva`, `len` of them.
fn code(base: usize, rva: usize, len: usize) -> &'static [u8] {
    // SAFETY: the table is for this exact image (its hash), mapped at `base`;
    // its offsets lie inside it.
    unsafe { std::slice::from_raw_parts((base + rva) as *const u8, len) }
}

/// What `site`'s load (`C5 FA 10 0D disp32`, `vmovss xmm1, [rip+disp32]`)
/// reads, as an offset in the image; `None` if it is not that instruction.
fn loaded_from(site: &Code) -> Option<usize> {
    if site.bytes.len() != 8 || site.bytes[..4] != [0xC5, 0xFA, 0x10, 0x0D] {
        return None;
    }
    let disp = i32::from_le_bytes([site.bytes[4], site.bytes[5], site.bytes[6], site.bytes[7]]);
    (site.rva + 8).checked_add_signed(disp as isize)
}

/// Both strength loads are made to call their stubs, or neither.
fn aim_vignette(e: &Effects, base: usize) -> Result<(), String> {
    let sites = [e.aim_strength, e.fast_strength];
    let mut froms = Vec::new();
    for site in &sites {
        if code(base, site.rva, site.bytes.len()) != site.bytes {
            return Err(format!("the code at title+{:#x} is not the one expected", site.rva));
        }
        froms.push(loaded_from(site).ok_or_else(|| format!("title+{:#x} is not a strength load", site.rva))?);
    }
    // The constant is the one the table says.
    if code(base, e.minus_one, 4) != (-1.0f32).to_le_bytes() {
        return Err(format!("title+{:#x} does not hold -1.0", e.minus_one));
    }
    let flag = patch_flag(Startup::AimVignette);
    for (site, from) in sites.iter().zip(froms) {
        let stub = strength_stub(base + from, base + e.minus_one, flag);
        // SAFETY: a whole instruction of this exact image, compared above; the
        // stub does what it did, or loads another number; no title code runs
        // yet. (One patched and not the other leaves each working.)
        unsafe { larp_loader::call_code(base + site.rva, site.bytes, &stub) }
            .map_err(|e| format!("title+{:#x} not written: {e}", site.rva))?;
    }
    Ok(())
}

/// The stub in place of a strength load (`vmovss xmm1, [from]`): the load
/// as it was, or of the `-1.0f` at `minus_one` while the byte at `flag` is
/// set. Registers and flags are left as they were but xmm1.
fn strength_stub(from: usize, minus_one: usize, flag: usize) -> Vec<u8> {
    let mut s: Vec<u8> = vec![0x50, 0x9C]; // push rax ; pushfq
    let address = |s: &mut Vec<u8>, of: usize| {
        s.extend([0x48, 0xB8]); // mov rax, imm64
        s.extend((of as u64).to_le_bytes());
    };
    address(&mut s, flag);
    s.extend([0x80, 0x38, 0x00]); // cmp byte [rax], 0
    // mov rax, imm64 is ten bytes: past it, the other one is skipped.
    s.extend([0x75, 0x0C]); // jne left_out
    address(&mut s, from);
    s.extend([0xEB, 0x0A]); // jmp load
    address(&mut s, minus_one); // left_out
    s.extend([0xC5, 0xFA, 0x10, 0x08]); // load: vmovss xmm1, [rax]
    s.extend([0x9D, 0x58, 0xC3]); // popfq ; pop rax ; ret
    s
}

/// The stub that stands in place of the call of performance mode's
/// modifiers: x64, Windows calling convention, for this run's addresses.
fn lens_flare_stub(e: &Effects, base: usize, original: usize, flag: usize) -> Vec<u8> {
    let mut s: Vec<u8> = Vec::new();
    let call_abs = |s: &mut Vec<u8>, to: usize| {
        s.extend([0x48, 0xB8]); // mov rax, imm64
        s.extend((to as u64).to_le_bytes());
        s.extend([0xFF, 0xD0]); // call rax
    };
    s.extend([0x48, 0x83, 0xEC, 0x28]); // sub rsp, 28h
    // The title's own call, its argument registers as they came.
    call_abs(&mut s, original);
    s.extend([0x48, 0x89, 0x44, 0x24, 0x20]); // mov [rsp+20h], rax (its result)
    // Nothing more while lens flare is on.
    s.extend([0x48, 0xB8]); // mov rax, flag
    s.extend((flag as u64).to_le_bytes());
    s.extend([0x80, 0x38, 0x00]); // cmp byte [rax], 0
    let flare_at = s.len();
    s.extend([0x74, 0x00]); // je done
    s.extend([0x48, 0xB9]); // mov rcx, set
    s.extend(((base + e.modifier_set) as u64).to_le_bytes());
    s.push(0xBA); // mov edx, hash
    s.extend(e.lens_flares_min.to_le_bytes());
    call_abs(&mut s, base + e.find_modifier);
    s.extend([0x48, 0x85, 0xC0]); // test rax, rax
    let jump_at = s.len();
    s.extend([0x74, 0x00]); // je done
    s.extend([0xB9]); // mov ecx, 1.0f
    s.extend(1.0f32.to_bits().to_le_bytes());
    s.extend([0xC5, 0xF9, 0x6E, 0xC9]); // vmovd xmm1, ecx
    s.extend([0x48, 0x89, 0xC1]); // mov rcx, rax
    s.extend([0x41, 0xB8, 0xFF, 0xFF, 0xFF, 0xFF]); // mov r8d, -1
    call_abs(&mut s, base + e.apply_modifier);
    let done = s.len();
    s[jump_at + 1] = (done - jump_at - 2) as u8;
    s[flare_at + 1] = (done - flare_at - 2) as u8;
    s.extend([0x48, 0x8B, 0x44, 0x24, 0x20]); // mov rax, [rsp+20h]
    s.extend([0x48, 0x83, 0xC4, 0x28]); // add rsp, 28h
    s.push(0xC3); // ret
    s
}

/// The call is made to call the stub.
fn lens_flare(e: &Effects, base: usize) -> Result<(), String> {
    let call = e.lens_flare_call;
    if call.bytes.len() != 5 || call.bytes[0] != 0xE8 || code(base, call.rva, 5) != call.bytes {
        return Err(format!("the call at title+{:#x} is not the one expected", call.rva));
    }
    let rel = i32::from_le_bytes([call.bytes[1], call.bytes[2], call.bytes[3], call.bytes[4]]);
    let original = (base + call.rva + 5).wrapping_add_signed(rel as isize);
    let stub = lens_flare_stub(e, base, original, patch_flag(Startup::LensFlare));
    // SAFETY: a direct call of this exact image, compared above; the stub
    // does what the call did and more, with the registers the call takes
    // and leaves; no title code runs yet.
    unsafe { larp_loader::call_code(base + call.rva, call.bytes, &stub) }
        .map_err(|e| format!("title+{:#x} not written: {e}", call.rva))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EFFECTS: Effects = Effects {
        aim_strength: Code { rva: 0x49_6AC9, bytes: &[0xC5, 0xFA, 0x10, 0x0D, 0xB3, 0x0F, 0x70, 0x07] },
        fast_strength: Code { rva: 0x49_6B7A, bytes: &[0xC5, 0xFA, 0x10, 0x0D, 0x1E, 0x0F, 0x70, 0x07] },
        minus_one: 0x615_A010,
        lens_flare_call: Code { rva: 0x49_4DCB, bytes: &[0xE8, 0xE0, 0x00, 0x00, 0x00] },
        find_modifier: 0x49_4D20,
        apply_modifier: 0x52A_9890,
        modifier_set: 0xAB4_68C0,
        lens_flares_min: 0x17E9_AD94,
    };

    #[test]
    fn the_loads_are_read_and_their_stubs_branch_to_the_other() {
        assert_eq!(loaded_from(&EFFECTS.aim_strength), Some(0x49_6AD1 + 0x0770_0FB3));
        assert!(loaded_from(&Code { rva: 0, bytes: &[0x90; 8] }).is_none());
        let stub = strength_stub(0x1111, 0x2222, 0x3333);
        let jne = stub.iter().position(|&b| b == 0x75).unwrap();
        let left_out = jne + 2 + stub[jne + 1] as usize;
        assert_eq!(stub[left_out..left_out + 4], [0x48, 0xB8, 0x22, 0x22]);
        // The other way loads from where it did, then jumps to the load.
        assert_eq!(stub[jne + 2..jne + 6], [0x48, 0xB8, 0x11, 0x11]);
        let jmp = jne + 12;
        assert_eq!(stub[jmp], 0xEB);
        let load = jmp + 2 + stub[jmp + 1] as usize;
        assert_eq!(stub[load..load + 4], [0xC5, 0xFA, 0x10, 0x08]);
    }

    #[test]
    fn the_stub_is_whole_and_jumps_to_its_end() {
        let stub = lens_flare_stub(&EFFECTS, 0x1_4000_0000, 0x1_4049_4EB0, 0x1000);
        assert!(stub.len() < 160);
        assert_eq!(*stub.last().unwrap(), 0xC3);
        let je = stub.iter().position(|&b| b == 0x74).unwrap();
        // The branch lands on `mov rax, [rsp+20h]`.
        let to = je + 2 + stub[je + 1] as usize;
        assert_eq!(stub[to..to + 5], [0x48, 0x8B, 0x44, 0x24, 0x20]);
    }
}
