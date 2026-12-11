# VODKA v0.5.4 performance port: audit

- Source: https://github.com/skuza-oss/vodka at `901ec6c` (v0.5.4), compared with `7c48fd8` (v0.4.15, the last
  port). GPL-3.0-or-later, as Larper.
- Starting point: commit `611860c` (Larper as it was before this port). One commit per change after it, so each can
  be read with `git show` or undone with `git revert`.

## What is and is not verified

| Check | Result |
|---|---|
| Tests, whole workspace (release, LTO off, 16 codegen units) | 592 passed, 0 failed, 36 ignored. Before the port: 569 passed. |
| Optimized release build (fat LTO) | Builds. |
| Two `larp-hle` tests under fat LTO | `the_coprocessor_table_has_room_after_its_last_method` and `the_queue_table_has_room_after_its_last_method` fail, before the port as well as after. |
| 22 optional shaders | Compile, pass the binding check and make host pipelines on an RTX 5070 Ti. |
| Frame rate, stutter, memory, picture and sound in game | **Not measured. Nothing was run in the game.** |

The one timing taken is synthetic: the driver shader cache scan over a 100,000-region allocation went from 38.8 ms to
0.65 ms (`cargo test --release -p larp-gpu scan_cost -- --ignored --nocapture`). It runs about once a minute on a
background thread, so do not expect it to show in the frame rate.

VODKA's own figure of +27% in CPU-bound scenes rests mostly on deferred command lists and async compute. The first
is off by default here and the second is not ported. Expect much less than that figure with default settings.

## Ported

| Change | Main files |
|---|---|
| AVX2 guarded memory copy | `safecopy.rs` |
| Lock-free `resource::hosted` | `resource.rs` |
| Descriptor staging fast paths, per-frame scratch reuse, BVH arena cache | `descriptor/stage.rs`, `heap_events.rs`, `bvh.rs` |
| Sleep on the fence in place of the game's wait loop (on; `LARP_OPT_FENCE_WAIT=0`) | `fence.rs`, `apps/larp/src/hooks.rs`, `larp-game/src/hooks.rs` |
| Pipeline compile workers limited by available memory | `pipeline/make.rs` |
| One shared device and bounded workers for `translate --pipelines` | `apps/larp/src/translate.rs` |
| Deferred command lists (**off**; `LARP_DEFER_LISTS=1` or `auto`) | `list/thin.rs`, `list/thin/adapt.rs`, `list.rs`, `queue.rs` |
| Shadow copies released outside the table lock | `shadow.rs`, `host.rs` |
| Tagged view-shape index, 2-way shape cache, cheaper record reads | `descriptor.rs` |
| No split planning for submissions too small to split | `host/sendprep.rs` |
| Ray tracing: live table built without per-entry clones; build descriptions read in place | `rt.rs` |
| Buffer lookups cached by span; draw counters per thread | `draw.rs`, `shadow.rs` |
| Pipeline name noted once per list | `draw.rs`, `host.rs` |
| Faster driver shader cache scan | `drivercache.rs` |
| Real-time DirectStorage reads in their own priority class | `larp-hle/src/modules/dstorage.rs` |
| 22 replacement shaders (**off**; `LARP_OPTIONAL_SHADERS=1`) | `shaders/optional/`, `shader_replace.rs`, `apps/larp/build.rs` |

Fixes that came with ported files: a failed write back to game memory is no longer counted as stored, a read-lock
fix in `wcheap.rs`, and `console_insn` answers now expire.

## Adapted

- `safecopy` keeps Larper's stricter rule for when memory may be read in place.
- Deferred lists use Larper's own list opening and closing, and ship off.
- The shape cache keeps Larper's smaller size (1,024 entries, not 8,192).
- Split planning keeps Larper's limit of up to 8 parts.
- The new shaders are a separate opt-in set rather than part of the default one.

## Already present in Larper

- Bounded pipeline blob writer queue.
- Striped per-slot descriptor locks (VODKA's lock-free `make_from` path was therefore not added).
- Lock-free committed-heap lookup (`RangeSet`).
- High residency priority for the alias pool.
- Tighter video memory placement limit on small cards.
- Sharded graphics-heap announcements (`LARP_FEED_SHARDS`).
- Repeated root constants skipped.
- Frame-gated mip trimming.

## Left out

| Item | Reason |
|---|---|
| Per-list `byte_views` cache | A cache hit skips `readable()`, which asks for the view's memory to be refreshed. Risk of stale data. |
| Texture-use cache in `HostList::uses` | Decides barriers; a wrong hit corrupts the picture. |
| Pre-creating mips ahead (`made_ahead`) | Larper removed it on purpose. |
| DirectStorage workers at normal priority | Larper chose below-normal on purpose; no measurement either way. |
| 87 shaders both have, with different text | Larper's are kept. Since v0.4.15 VODKA changed only one shared file, `2561af9577c47289`: it added `precise` to many values, a matter of exact results and not of speed. |
| Parallel shader store hashing, startup burst workers, comment-insensitive cache hash | Little or no gain here; the last would retranslate every shader once. |
| Audio denormal and priority changes | Larper has no such worker threads. |
| `prepare-shaders` command | Larper does not have the command it extends. |
| XeSS, weather fix, population sliders, mouse changes | Features and fixes, not performance. |

## Second pass: async compute, draw path, translator, pipeline cache, Ray Reconstruction, DLSS

Ported:

| Change | Why |
|---|---|
| The once-a-frame heap buffer views pass publishes its frame only when finished (larp #5504) | A second recording thread could go on before the refreshes were recorded. |
| `depth_bounds` uses the list's held `ID3D12GraphicsCommandList7` | No `QueryInterface` per call. Too small to measure. |
| Compact pixel exports go to the enabled `SV_Target` rows; the decoration blur's scalar reads are bounded (larp #3259, #3260, #3261) | Mirror makeup turned faces dark and glossy. Shaders are translated again once. |
| The frame log line counts title list submissions per host queue | Shows whether there is any compute work to overlap. |

Not ported:

| Item | Reason |
|---|---|
| Async compute queue (`LARP_ASYNC_COMPUTE`) | With more than five recording threads, the default, Larper switches the title's async compute off (`apps/larp/src/subrender.rs`), and VODKA does the same. Little or nothing may reach the compute queue, and VODKA's changelog reports device removals from its compute-typed queue. Dropped on 2026-12-10: a run at the defaults logged 0.0 compute submissions a frame throughout (about 45 to 50 graphics ones in the city). Five recording threads were not measured. |
| Standing-table fast path, persistent-table direct index, batched COM holds, command signature cache | CPU time only, not measurable at the GPU-bound spots tested, and the first touches table locking. |
| Per-list `byte_views` cache, writing only the changed root constants | Risk of stale data; the second touches root arguments, where an NVIDIA driver bug is known. |
| Optimizer passes of `emit/bitcode/opt.rs` | Mostly older than v0.4.15, about 13,000 lines against 1,200. No evidence of a frame time gain after the driver's own compiler, and every shader would need checking. |
| RTX 50 auto-exposure fix | It repairs VODKA's `narrow_raw_loads` pass, which Larper does not have. |
| Ray Reconstruction descriptor ring, `pre_exposure` check | Already present (`rrdecode.rs` keeps 16 heaps in turn; `dlss.rs`). |
| Bounded pipeline blob writer, low-memory throttling of compile workers | Already present. |
| DLSS frame generation fixes | They are in VODKA's Streamline path; Larper drives NGX itself by default. |

## Remaining gaps

- Graphics-heap write coalescing (`heapfeed`), joining of consecutive submissions
  (`LARP_COALESCE_SENDS`), raised priority for the submission threads: each changes submission order or memory
  coherence and needs testing in the game.
- Draw path and translator optimizations above.

Non-performance fixes seen and not ported, worth a later look: DirectStorage file lifetime (larp #5461), completion
callback lifetime (larp #5490), ray tracing update compatibility (larp #5464), typed buffer view slack
(larp #5488, #5522), ray tracing ordering across queues.

## Trying it

1. Install the new `larp.exe` with the switches at their defaults and play the same spot as before; compare the
   F3 figures.
2. Then one switch at a time: `LARP_DEFER_LISTS=auto`, then `LARP_OPTIONAL_SHADERS=1` (copy
   `shader-replace/optional` beside the other replacements).
3. If something breaks, `LARP_OPT_FENCE_WAIT=0` is the one default-on change that hooks the game's own code.
