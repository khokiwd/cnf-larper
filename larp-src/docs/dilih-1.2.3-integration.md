# larp-dilih 1.2.3 integration

Local DelusionFix test build based on `v1.6.0`. The [larp-dilih 1.2.3
release](https://github.com/RicerBoy/DropItLikeItsHot/releases/tag/v1.2.3)
reported a 17% gain in one RTX 5080 comparison against larp-dilih 1.2.2.
That comparison changed several defaults and is not a DelusionFix benchmark.

## What's new here

- **Skodar:** Supplies the actual game camera when available, resets camera
  history after interruptions, and tags a HUD-free picture where one can be
  captured. The extra colour surfaces are bounded, and their reuse observes
  both the graphics command fence and Streamline's input-completion policy.
  Skodar is still selected explicitly and needs a restart.
- **DLSS:** Sanitizes non-finite jitter, motion scales, exposure, and frame
  duration before NGX evaluation (ZerefDragnee1l).
- **HDR:** Picks the HDR scene as the base when the game sends the UI plane
  first (Mathi5); makes SDR UI conversion honor premultiplied alpha; passes
  HDR10 to the native DLSS, FSR and MVFG paths (ZerefDragnee1l). Also carries
  HDR metadata, checks secondary outputs, and caches PQ encoding for opaque
  overlay pixels (Darner, sov87).
- **Lighting:** Ports the remaining cleanup-pass restriction for the
  deferred-light shader so its compiled cache key reflects the restriction.
  The other whole-wave rules were already in DelusionFix. The separately
  maintained replacement HLSL for local shadows is absent from the source ZIP.
- **Audio and input:** Preserves concurrent title flags when updating XMA
  context fields. The bounded overlap marker and pooled Opus decoder were
  already present. DualSense preserves normal rumble on either trigger when
  only the other one has a custom effect (smacket).
- **Streaming:** DirectStorage keeps the topology-selected worker pool and
  adds a default RAM cap, bounded bypasses of blocked staging requests, and
  earlier staging release before mip upload. Explicit worker counts still
  win. Thicker 3D texture mip chains use less tiling work (Zeref).
- **Pacing and RAM:** Default Reflex follows Frame Generation, with explicit
  On/Off/Boost choices still available and Streamline enforcing its Reflex
  requirement. The optional Reflex limiter also enables Reflex in default
  mode. NVIDIA driver-cache scans stop after the first five checks unless
  `LARP_DRIVER_CACHE_PRESSURE_MB` opts into session-long pressure trimming.

## Comparing with v1.6.0

- Keep the same save, Series profile, resolution and graphics options. Let
  shader compilation settle before comparing frame times. Record sustained
  VRAM use and the rate of long frames alongside average FPS.
- For the reported indoor shafts, compare the same room, camera, and time
  of day. The shader change is a candidate to retest, not a confirmed fix.
- The priority-only thread experiment already exists: `LARP_RECORD_SIDE=1`,
  `LARP_RECORD_SIDE_PARTS=priority`, and `LARP_PRIORITY_BOOST=keep`. Denormal
  flushing is already on. The copy slab and buffer-ahead features are also
  already in DelusionFix. Keep the existing affinity and RT defaults when
  isolating other changes.
- The newer write-combined heap retention, automatic Skodar selection, and
  larp-dilih's ray-tracing preset defaults are not included in this batch.
