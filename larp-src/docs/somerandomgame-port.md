# SomeRandomGame performance port

- Source: https://github.com/NoneNameDev/SomeRandomGame at `6bf75c5` (GPL-3.0). Paths below are under its `src/`.
- Starting point: commit `a708c2d`. `git log a708c2d..` lists the changes; each commit can be reverted.

## Ported

| Change | Upstream | Here | Switch (old behaviour) | Expected benefit (estimate) |
|---|---|---|---|---|
| Merge a call's global barriers | `larp-gpu/src/barriers.rs` | same | `LARP_BARRIER_MERGE=0` | Fewer barriers for the driver; small |
| Name accesses in the wait before a buffer copy | `barriers.rs` | same | `LARP_COPY_WAIT_NAMED=0` | Correctness (upstream saw stale reads on an RTX 3060), not speed |
| Upload a buffer once per submission | `larp-gpu/src/host.rs` | `host.rs` `submit` | `LARP_UPLOAD_ONCE=0` | Less CPU and copy work when lists share buffers |
| No private-data lock or name conversion when unused | `larp-gpu/src/object.rs` | same | none | CPU on object release and naming; small |
| Indirect signatures by reference | `larp-gpu/src/draw.rs` | same | none | One COM AddRef/Release less per indirect call; very small |
| Heap pass does not re-visit its own writes | `draw.rs`, `descriptor/host.rs` | same | `LARP_HEAP_LOOKS=all` | CPU in draw recording with bindless shaders |
| Several texture detiling threads | `larp-gpu/src/texevents.rs` (7ef12f7) | same | `LARP_TEXTURE_THREADS=1` | Faster texture streaming bursts; less late detiling at drain |
| Decode cache hit read into the destination | `larp-hle/src/modules/dstorage/store.rs` | same, `dstorage.rs` | `LARP_DSTORAGE_HIT_DIRECT=0` | One allocation and one copy less per hit |
| Larger DirectStorage in-flight budget | `dstorage.rs` | same | `LARP_DSTORAGE_STAGING_X=1` | Faster streaming where decode is the limit; up to 256 MiB more in flight |
| Depth upscale replacement shader (optional) | `shaders/replace/53bf43a0abccda0e.compute.hlsl` | `shaders/optional/` | read only with `LARP_OPTIONAL_SHADERS=1` | Unknown |

Differences from upstream: barriers that include depth-stencil write are never merged (the driver on an RTX 5070 Ti
refuses those merges and the command list does not close); each texture address always goes to the same thread, so
two reads of it cannot finish out of order; the staging multiple is capped at 16.

## Already present

Sorted copy runs, AVX2 change detection, one copy list per send, idle sweep without draining the GPU, tabled XMA
IMDCT, AVX2 BCPack, reaper at normal priority, non-blocking held-release checks, buffer-slot bitset, heap table fast
path, DirectStorage destination index, RAM-capped decode workers with priorities, per-thread source scratch buffer,
per-thread command signature cache, fence wait, D3D12 background work off, priority boost handling, exact barrier
deduplication, libdeflate for zlib streams and libopus for Opus audio (both on by default here).

## Not ported

| Upstream item | Reason |
|---|---|
| Heap pass on another thread (`heapahead.rs`), in-place heaps (`inplace.rs`) | Change when and how bytes reach the GPU; cannot be verified without long in-game testing, and stale buffers end runs |
| `FEED_COPY=unlocked` | The heap feed here is already sharded with in-place writes |
| Viewport, scissor and other state deduplication | Little CPU to gain; the layer's own passes change list state, so a stale cache would draw wrongly |
| Skipping empty command lists | Needs recorded-work tracking at every call site; gain unmeasured |
| Shader translator rework (`emit/bitcode/opt_ext.rs` and others) | Changes every shader; upstream publishes no measurement of a gain |
| Card memory share threshold 9.5 GiB | Does not apply to a 16 GB card |
| Thread priority and QoS settings, system shader cache off, shader pre-packing | System-wide behaviour with no measured gain; mip pipeline pre-creation was removed here on purpose |
| CCD pinning | Single-CCD processor |
| Frame generation changes, gameplay and controller features | Quality or features, not performance of the current settings |

## What is and is not verified

| Check | Result |
|---|---|
| Tests, whole workspace (release, LTO off, 16 codegen units) | `cargo test --release --workspace`: 604 passed, 0 failed, 37 ignored |
| New barriers on the real driver (RTX 5070 Ti) | `cargo test --release -p larp-gpu --lib merge_device -- --ignored`: the named wait and 46,400 merges close |
| Other device tests (`-- --ignored`, `LARP_D3D12_DEBUG=1`) | 18 passed; 2 fail for lack of setup (`LARP_PSO_SAMPLE_CACHE` unset; Skodar not chosen in settings) |
| Optional shaders | `translate all` over the game's shaders with `LARP_OPTIONAL_SHADERS=1`: 108 programs replaced, none refused, the new one among them |
| Fat LTO release build | `cargo build --release -p larp`: builds |
| Frame rate, stutter, load times, picture in game | **Not measured. Nothing was run in the game.** |
