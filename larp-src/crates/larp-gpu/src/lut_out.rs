//! The RAW and LOG workflows of `crate::lut`, where the title makes its output
//! table. Its final composite takes the graded scene (linear BT.709 light,
//! 18% grey at 0.18, exposure applied, no tone curve yet) through a 3D table
//! indexed by `log2(light) / 14 + 0.5950867` and shows what comes out. A
//! compute program of the title's writes that table each time; with a RAW or
//! LOG table or view chosen, a dispatch of ours follows it and writes the
//! table again from the same light: ARRI LogC3 or plain sRGB, through the
//! user's table if there is one. The highlights the tone curve would have
//! rolled off are all there, and the HUD, drawn later, is untouched.
//!
//! HDR output only. The composite's target then holds linear light, so the
//! table is written as the light of the SDR picture wanted; that target is kept
//! after each composite ([`capture`]) and presented at paper white
//! (`crate::planes`) in place of the scene plane the title's HDR mapping makes
//! of it, which would bend the values.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::barriers::{ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, LAYOUT_COMMON, LAYOUT_RENDER_TARGET};
use crate::lut::{Kind, Loaded};

/// The programs that write the output table. Their own input grids differ; the
/// composite's, which is what ours follows, does not.
const WRITERS: [&str; 10] = [
    "f5f3e7a4fd114860", "56a4ccd7485ca6c1", "c381deaed1adb29e", "9cf35ba02ea589f6", "1a0a305c61e851fe",
    "474db64ab6b90210", "1f4ca3208920a79e", "705dcca53f3f0188", "58ff7d703cd65090", "0a7786dbdb402c02",
];

/// Whether a program of `stage` and `hash` is one of [`WRITERS`].
pub(crate) fn writer(stage: &str, hash: &str) -> bool {
    stage == "compute" && WRITERS.contains(&hash)
}

/// The pixel program of the title that blends its interface plane into its HDR
/// picture.
pub(crate) fn blend(hash: &str) -> bool {
    hash == "6cf64d35bc433830"
}

/// A graded picture's light, in nits, under the display's `peak`: the twin of
/// the shader's shoulder.
#[cfg(test)]
fn roll(nits: f32, peak: f32) -> f32 {
    let knee = 0.75 * peak;
    let room = peak - knee;
    if nits > knee { knee + room * (1.0 - (-(nits - knee) / room).exp()) } else { nits }
}

/// The peak of the display, in nits: what the LOG-C3 view is shown at.
pub(crate) fn peak() -> f32 {
    crate::hdr::display_info().map_or(1000.0, |i| i[1])
}

/// The table or view to write over the title's, if one is chosen.
pub(crate) fn wanted() -> Option<Arc<Loaded>> {
    crate::lut::current().filter(|l| matches!(l.kind, Kind::Raw | Kind::Log | Kind::Di | Kind::LogPq) && crate::hdr::hdr_active())
}

static REPLACED: AtomicBool = AtomicBool::new(false);

/// Whether the title's table has been written over at all.
pub(crate) fn replaced() -> bool {
    REPLACED.load(Relaxed)
}

const SOURCE: &str = concat!(
    crate::lut::hlsl!(),
    r#"
Texture3D<float4> table : register(t0);
RWTexture3D<float4> output : register(u0);
SamplerState linear_clamp : register(s0);
cbuffer Constants : register(b0) {
    uint logc;        // 3: LogC3 in, PQ out; 2: LogC3 in, DaVinci Intermediate out; 1: LogC3; 0: RAW
    uint use_table;
    float table_size;
    float paper;      // paper white, in nits
    float3 domain_min;
    float peak;       // the display's peak, in nits
    float3 domain_scale;
    float pad3;
    float4 to_wide[3];
    float4 from_dwg[3];
};
// ARRI LogC3, EI 800.
float3 pq_nits(float3 pq) {
    float3 p = pow(max(pq, 0.0), 1.0 / 78.84375);
    return pow(max(p - 0.8359375, 0.0) / max(18.8515625 - 18.6875 * p, 1e-6), 1.0 / 0.1593017578125) * 10000.0;
}
float3 di_decode(float3 y) {
    return y > 0.02740668 ? exp2(y / 0.07329248 - 7.0) - 0.0075 : y / 10.44426855;
}
// Light of a graded HDR picture, in nits, kept under the display's peak: the
// top quarter of the range is a soft shoulder.
float3 roll(float3 n) {
    float knee = 0.75 * peak;
    float room = peak - knee;
    return n > knee ? knee + room * (1.0 - exp(-(n - knee) / room)) : n;
}
float3 logc3(float3 x) {
    return x > 0.010591 ? 0.247190 * log10(5.555556 * max(x, 0.0) + 0.052272) + 0.385537 : 5.367655 * x + 0.092809;
}
[numthreads(4, 4, 4)]
void main(uint3 id : SV_DispatchThreadID) {
    uint3 size;
    output.GetDimensions(size.x, size.y, size.z);
    if (any(id >= size)) return;
    // The light the composite looks this entry up for.
    float3 at = float3(id) / float3(size - 1);
    float3 light = max(exp2(14.0 * (at - 0.5950867)) - 0.00310505, 0.0);
    float3 wide = float3(dot(to_wide[0].xyz, light), dot(to_wide[1].xyz, light), dot(to_wide[2].xyz, light));
    float3 seen = logc != 0 ? logc3(wide) : lut_srgb_encode(saturate(light));
    if (use_table != 0) seen = lut_at(table, linear_clamp, seen, table_size, domain_min, domain_scale);
    if (logc == 3) {
        // A table out to HDR10 (PQ, BT.2020): its nits, the composite's unit
        // being paper white.
        float3 wide2020 = pq_nits(seen);
        float3 lin = max(float3(dot(from_dwg[0].xyz, wide2020), dot(from_dwg[1].xyz, wide2020), dot(from_dwg[2].xyz, wide2020)), 0.0);
        output[id] = float4(roll(lin) / paper, 1.0);
        return;
    }
    if (logc == 2) {
        // A table out to DaVinci Intermediate: scene light, 18% grey at 0.18,
        // shown as HDR light with paper white at 1.0 (not clipped), the
        // composite's unit being paper white.
        float3 dwg = di_decode(seen);
        float3 lin = max(float3(dot(from_dwg[0].xyz, dwg), dot(from_dwg[1].xyz, dwg), dot(from_dwg[2].xyz, dwg)), 0.0);
        output[id] = float4(roll(lin * paper) / paper, 1.0);
        return;
    }
    // The composite writes light: that of this picture on an SDR screen.
    output[id] = float4(pow(saturate(seen), 2.2), 1.0);
}
"#
);

const CONSTANTS: u32 = 36;

fn constants(lut: &Loaded) -> [u32; CONSTANTS as usize] {
    let c = &lut.cube;
    let mut out = [0u32; CONSTANTS as usize];
    out[0] = match lut.kind {
        Kind::LogPq => 3,
        Kind::Di => 2,
        Kind::Log => 1,
        _ => 0,
    };
    out[1] = u32::from(!lut.view);
    out[2] = (c.size as f32).to_bits();
    out[3] = crate::hdr::paper_white().to_bits();
    out[7] = peak().to_bits();
    for i in 0..3 {
        out[4 + i] = c.min[i].to_bits();
        out[8 + i] = (1.0 / (c.max[i] - c.min[i])).to_bits();
        for (j, v) in crate::lut::TO_WIDE[i].iter().enumerate() {
            out[12 + 4 * i + j] = v.to_bits();
        }
        for (j, v) in (if lut.kind == Kind::LogPq { crate::lut::FROM_2020 } else { crate::lut::FROM_DWG })[i].iter().enumerate() {
            out[24 + 4 * i + j] = v.to_bits();
        }
    }
    out
}

/// Descriptor pairs (table, output) in the ring.
const VIEWS: u32 = 64;
/// Tables kept for lists still to run.
const KEPT: usize = 8;

struct Table {
    load: u64,
    texture: ID3D12Resource,
    _upload: ID3D12Resource,
}

pub(crate) struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    heap: ID3D12DescriptorHeap,
    step: u32,
    next: AtomicU32,
    tables: Mutex<VecDeque<Table>>,
}

impl Pass {
    pub(crate) fn new(device: &ID3D12Device) -> Result<Pass, String> {
        let code = crate::host::compile(SOURCE, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| e.to_string())?;
        let range = |kind, offset| D3D12_DESCRIPTOR_RANGE {
            RangeType: kind,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: offset,
        };
        let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1)];
        let parameters = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: CONSTANTS },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                        NumDescriptorRanges: ranges.len() as u32,
                        pDescriptorRanges: ranges.as_ptr(),
                    },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let sampler = D3D12_STATIC_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            ..Default::default()
        };
        let desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: parameters.len() as u32,
            pParameters: parameters.as_ptr(),
            NumStaticSamplers: 1,
            pStaticSamplers: &sampler,
            ..Default::default()
        };
        let e = |e: windows::core::Error| e.to_string();
        let mut blob = None;
        // SAFETY: a description whose arrays outlive the call.
        unsafe { D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None) }.map_err(e)?;
        let blob = blob.ok_or("no root signature")?;
        // SAFETY: the blob's bytes.
        let root: ID3D12RootSignature = unsafe {
            device.CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()))
        }
        .map_err(e)?;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            // SAFETY: a borrowed pointer the description never releases.
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        // SAFETY: a description of live objects and bytes.
        let pipeline = unsafe { device.CreateComputePipelineState(&desc) }.map_err(e)?;
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: 2 * VIEWS,
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        // SAFETY: plain creation and a query.
        let heap: ID3D12DescriptorHeap = unsafe { device.CreateDescriptorHeap(&desc) }.map_err(e)?;
        // SAFETY: as above.
        let step = unsafe { device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
        Ok(Pass { root, pipeline, heap, step, next: AtomicU32::new(0), tables: Mutex::new(VecDeque::new()) })
    }

    /// `lut`'s table as a texture, its upload recorded into `list` the first
    /// time.
    fn table(&self, device: &ID3D12Device, list: &ID3D12GraphicsCommandList, lut: &Loaded) -> Option<ID3D12Resource> {
        let mut tables = self.tables.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(t) = tables.iter().find(|t| t.load == lut.load) {
            return Some(t.texture.clone());
        }
        let (texture, upload, footprint) = crate::postfx::upload_table(device, &lut.cube)
            .map_err(|e| tracing::warn!("colour LUT: no texture for the table: {e}"))
            .ok()?;
        crate::postfx::record_table_copy(list, &texture, &upload, footprint);
        if tables.len() == KEPT {
            tables.pop_front();
        }
        tables.push_back(Table { load: lut.load, texture: texture.clone(), _upload: upload });
        Some(texture)
    }

    /// Records into `list` the writing of `output` (a 3D texture, `size` a
    /// side, in the unordered-access layout, just written by the title) again
    /// from `lut`. `view` makes its unordered-access view at the handle.
    pub(crate) fn record(
        &self,
        device: &ID3D12Device,
        list: &ID3D12GraphicsCommandList,
        output: &ID3D12Resource,
        size: u32,
        view: impl FnOnce(D3D12_CPU_DESCRIPTOR_HANDLE) -> bool,
        lut: &Loaded,
    ) -> bool {
        let Some(table) = self.table(device, list, lut) else { return false };
        let slot = (self.next.fetch_add(1, Relaxed) % VIEWS) * 2;
        // SAFETY: a live heap.
        let (cpu, gpu) = unsafe { (self.heap.GetCPUDescriptorHandleForHeapStart(), self.heap.GetGPUDescriptorHandleForHeapStart()) };
        let cpu = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu.ptr + (slot * self.step) as usize };
        let gpu = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu.ptr + u64::from(slot * self.step) };
        let read = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_R16G16B16A16_UNORM,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE3D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture3D: D3D12_TEX3D_SRV { MipLevels: 1, ..Default::default() } },
        };
        // SAFETY: a slot of our heap and our live texture.
        unsafe { device.CreateShaderResourceView(&table, Some(&read), cpu) };
        if !view(D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu.ptr + self.step as usize }) {
            return false;
        }
        let order = D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                // SAFETY: a borrowed pointer the barrier never releases.
                UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                    pResource: unsafe { std::mem::transmute_copy(output) },
                }),
            },
        };
        let constants = constants(lut);
        let groups = size.div_ceil(4);
        // SAFETY: an open list; our heap, root signature and pipeline; the
        // two views made above; the title keeps its texture while the list
        // that wrote it runs.
        unsafe {
            list.ResourceBarrier(std::slice::from_ref(&order));
            list.SetDescriptorHeaps(&[Some(self.heap.clone())]);
            list.SetComputeRootSignature(&self.root);
            list.SetPipelineState(&self.pipeline);
            list.SetComputeRoot32BitConstants(0, CONSTANTS, constants.as_ptr().cast(), 0);
            list.SetComputeRootDescriptorTable(1, gpu);
            list.Dispatch(groups, groups, groups);
            list.ResourceBarrier(std::slice::from_ref(&order));
        }
        true
    }
}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| Pass::new(device).map_err(|e| tracing::warn!("colour LUT: RAW and LOG not available: {e}")).ok()).as_ref()
}

/// [`Pass::record`] on the host's device. True if recorded: the caller sets
/// the title's compute state again.
pub(crate) fn record(
    list: &ID3D12GraphicsCommandList,
    output: &ID3D12Resource,
    view: impl FnOnce(D3D12_CPU_DESCRIPTOR_HANDLE) -> bool,
    lut: &Loaded,
) -> bool {
    let Some(host) = crate::host::host() else { return false };
    let Some(pass) = pass(&host.device) else { return false };
    // SAFETY: a live resource.
    let desc = unsafe { output.GetDesc() };
    let size = desc.Width as u32;
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE3D || desc.Height != size || size < 2 {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::warn!("colour LUT: the title's output table is not the cube expected, left as it is"));
        return false;
    }
    let done = pass.record(&host.device, list, output, size, view, lut);
    if done && !REPLACED.swap(true, Relaxed) {
        tracing::info!(size, format = desc.Format.0, "colour LUT: the title's output table written from the scene's light");
    }
    done
}

/// Presents a kept picture is good for: the title has stopped drawing its 3D
/// picture or its interface (a menu, a loading screen) when this many pass
/// without one.
const FRESH: u32 = 3;
/// Composites narrower than this are not the picture.
const NARROWEST: u64 = 1280;

struct Capture {
    texture: ID3D12Resource,
    size: (u64, u32),
    format: DXGI_FORMAT,
    age: u32,
}

/// A picture kept, and the one before a change of size, which a present still
/// to run may read.
#[derive(Default)]
struct Slot {
    now: Option<Capture>,
    before: Option<ID3D12Resource>,
}

/// The composite kept, and the title's interface plane at the draw that
/// blends it into the HDR picture (which is not shown: its own mapping of the
/// interface, made to be tone mapped, would be wrong here).
static CAPTURE: Mutex<Slot> = Mutex::new(Slot { now: None, before: None });
static HUD: Mutex<Slot> = Mutex::new(Slot { now: None, before: None });

/// Records into `list` the keeping of `source`, in `layout` and viewed as
/// `view`, in `slot`.
fn keep(
    slot: &Mutex<Slot>,
    what: &str,
    list: &ID3D12GraphicsCommandList,
    source: &ID3D12Resource,
    layout: u32,
    view: Option<D3D12_RENDER_TARGET_VIEW_DESC>,
) {
    let Some(host) = crate::host::host() else { return };
    // SAFETY: a live resource.
    let desc = unsafe { source.GetDesc() };
    if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || desc.SampleDesc.Count != 1 || desc.Width < NARROWEST {
        return;
    }
    let format = view.map_or(desc.Format, |v| if v.Format.0 == 0 { desc.Format } else { v.Format });
    let size = (desc.Width, desc.Height);
    let mut held = slot.lock().unwrap_or_else(|e| e.into_inner());
    if held.now.as_ref().is_none_or(|c| c.size != size || c.format != format) {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let like = D3D12_RESOURCE_DESC { MipLevels: 1, DepthOrArraySize: 1, Flags: D3D12_RESOURCE_FLAG_NONE, ..desc };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain creation of a resource.
        let result = unsafe {
            host.device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &like, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
        };
        let Some(texture) = made.filter(|_| result.is_ok()) else {
            tracing::warn!(?result, what, "colour LUT: no texture to keep the picture in");
            return;
        };
        tracing::info!(width = size.0, height = size.1, format = format.0, what, "colour LUT: a picture is kept for the present");
        held.before = held.now.take().map(|c| c.texture);
        held.now = Some(Capture { texture, size, format, age: 0 });
    }
    let Some(kept) = held.now.as_mut() else { return };
    kept.age = 0;
    let location = |resource: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(resource) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    };
    let first = crate::postfx::FIRST;
    let [source_there, source_back] = crate::barriers::around(source, first, layout, ACCESS_COPY_SOURCE);
    let [kept_there, kept_back] = crate::barriers::around(&kept.texture, first, LAYOUT_COMMON, ACCESS_COPY_DEST);
    // SAFETY: an open list; the source in `layout`, as the title left it, and
    // ours, of its size and format, in the common one.
    unsafe {
        crate::barriers::record_textures(list, &[source_there, kept_there]);
        list.CopyTextureRegion(&location(&kept.texture), 0, 0, 0, &location(source), None);
        crate::barriers::record_textures(list, &[source_back, kept_back]);
    }
}

/// Records into `list` the keeping of `target`, which the composite has just
/// drawn, viewed as `view`.
pub(crate) fn capture(list: &ID3D12GraphicsCommandList, target: &ID3D12Resource, view: Option<D3D12_RENDER_TARGET_VIEW_DESC>) {
    keep(&CAPTURE, "the composite", list, target, LAYOUT_RENDER_TARGET, view);
}

/// Records into `list` the keeping of the interface plane `plane`, which the
/// draw of the title's that blends it into its HDR picture is reading (as a
/// shader resource).
pub(crate) fn capture_interface(list: &ID3D12GraphicsCommandList, plane: &ID3D12Resource) {
    keep(&HUD, "the interface", list, plane, crate::barriers::LAYOUT_SHADER_RESOURCE, None);
}

fn fresh(slot: &Mutex<Slot>) -> bool {
    slot.lock().unwrap_or_else(|e| e.into_inner()).now.as_ref().is_some_and(|c| c.age < FRESH)
}

fn aged(slot: &Mutex<Slot>) -> Option<(ID3D12Resource, DXGI_FORMAT)> {
    let mut held = slot.lock().unwrap_or_else(|e| e.into_inner());
    let kept = held.now.as_mut().filter(|c| c.age < FRESH)?;
    kept.age += 1;
    Some((kept.texture.clone(), kept.format))
}

/// Whether the next present shows the kept composite.
pub(crate) fn ready() -> bool {
    wanted().is_some() && fresh(&CAPTURE)
}

/// For a present: the kept composite and the format to view it as, if it is to
/// be shown.
pub(crate) fn captured() -> Option<(ID3D12Resource, DXGI_FORMAT)> {
    wanted()?;
    aged(&CAPTURE)
}

/// For a present: the kept interface plane, to be drawn over the composite.
pub(crate) fn interface() -> Option<(ID3D12Resource, DXGI_FORMAT)> {
    wanted()?;
    aged(&HUD)
}

#[cfg(test)]
mod device_tests {
    use super::*;
    use crate::lut::{Cube, FROM_2020, FROM_DWG, TO_WIDE, di_decode, log_encode};
    use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
    use windows::core::Interface;

    const SIZE: u32 = 32;
    const FORMAT: DXGI_FORMAT = DXGI_FORMAT_R32G32B32A32_FLOAT;

    /// The pass over an empty table of `SIZE`³: what it holds after.
    fn written(device: &ID3D12Device, lut: &Loaded) -> Vec<[f32; 4]> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE3D,
            Width: u64::from(SIZE),
            Height: SIZE,
            DepthOrArraySize: SIZE as u16,
            MipLevels: 1,
            Format: FORMAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0u64;
        // SAFETY: a query into locals.
        unsafe { device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut footprint), None, None, Some(&mut total)) };
        let made = |kind, desc: &D3D12_RESOURCE_DESC, state| {
            let heap = D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() };
            let mut resource: Option<ID3D12Resource> = None;
            // SAFETY: plain creation.
            unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, desc, state, None, &mut resource) }.unwrap();
            resource.unwrap()
        };
        let output = made(D3D12_HEAP_TYPE_DEFAULT, &desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        let buffer = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: total,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let back = made(D3D12_HEAP_TYPE_READBACK, &buffer, D3D12_RESOURCE_STATE_COPY_DEST);
        let pass = Pass::new(device).unwrap();
        // SAFETY: plain creation and recording on live objects; the work is
        // waited for before anything is dropped.
        unsafe {
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE).unwrap();
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COMPUTE, &allocator, None).unwrap();
            let view = |at| {
                device.CreateUnorderedAccessView(&output, None, None, at);
                true
            };
            assert!(pass.record(device, &list, &output, SIZE, view, lut));
            let transition = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: std::mem::transmute_copy(&output),
                        Subresource: 0,
                        StateBefore: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                        StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                    }),
                },
            };
            list.ResourceBarrier(std::slice::from_ref(&transition));
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&back),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&output),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            list.Close().unwrap();
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COMPUTE, ..Default::default() })
                .unwrap();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
            assert_eq!(device.GetDeviceRemovedReason(), Ok(()));
            let mut at = std::ptr::null_mut::<core::ffi::c_void>();
            back.Map(0, None, Some(&mut at)).unwrap();
            let pitch = footprint.Footprint.RowPitch as usize;
            let mut out = Vec::new();
            for row in 0..(SIZE * SIZE) as usize {
                let start = at.cast::<u8>().add(row * pitch).cast::<[f32; 4]>();
                out.extend_from_slice(std::slice::from_raw_parts(start, SIZE as usize));
            }
            back.Unmap(0, None);
            out
        }
    }

    fn light(i: u32) -> f32 {
        (((i as f32 / (SIZE - 1) as f32 - 0.595_086_7) * 14.0).exp2() - 0.003_105_05).max(0.0)
    }

    #[test]
    #[ignore = "requires a D3D12 device"]
    fn the_output_table_is_written_from_the_scene() {
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: plain device creation on the default adapter.
        unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device) }.unwrap();
        let device = device.unwrap();
        let identity = crate::postfx::lut_device_tests::cube(33, |c| c);
        let loaded = |kind, view, cube: &[[u16; 4]], size| Loaded {
            cube: Cube { size, min: [0.0; 3], max: [1.0; 3], texels: cube.to_vec() },
            kind,
            view,
            load: 1,
        };
        let colours = [[0, 0, 0], [31, 31, 31], [19, 19, 19], [25, 10, 5], [3, 20, 30]];
        let check = |out: &[[f32; 4]], want: &dyn Fn([f32; 3]) -> [f32; 3], tolerance: f32, what: &str| {
            for c in colours {
                let got = out[(c[0] + SIZE * (c[1] + SIZE * c[2])) as usize];
                let want = want(c.map(light));
                for i in 0..3 {
                    assert!((got[i] - want[i]).abs() <= tolerance, "{what} at {c:?}: {got:?}, not {want:?}");
                }
            }
        };
        let unit = 1.0f32;
        let light_of = |seen: [f32; 3]| seen.map(|v| v.powf(2.2) * unit);
        let logc = |l: [f32; 3]| TO_WIDE.map(|row| log_encode(row[0] * l[0] + row[1] * l[1] + row[2] * l[2]));
        let srgb = |l: [f32; 3]| {
            l.map(|v| {
                let v = v.min(1.0);
                if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
            })
        };
        // A table that changes nothing, read as one out to DaVinci
        // Intermediate: the LogC3 code is taken as DI.
        let paper = crate::hdr::paper_white();
        let davinci = |l: [f32; 3]| {
            let dwg = logc(l).map(di_decode);
            FROM_DWG.map(|row| roll((row[0] * dwg[0] + row[1] * dwg[1] + row[2] * dwg[2]).max(0.0) * paper, peak()) / paper)
        };
        check(&written(&device, &loaded(Kind::Di, false, &identity.texels, 33)), &davinci, 6e-2, "a DaVinci table that changes nothing");
        // A table that changes nothing, read as one out to HDR10: the LogC3
        // code is taken as PQ.
        let pq = |code: f32| {
            let p = f64::from(code).powf(1.0 / 78.84375);
            ((p - 0.8359375).max(0.0) / (18.8515625 - 18.6875 * p).max(1e-6)).powf(1.0 / 0.159_301_757_812_5) as f32 * 10000.0
        };
        let hdr10 = |l: [f32; 3]| {
            let nits = logc(l).map(pq);
            FROM_2020.map(|row| roll((row[0] * nits[0] + row[1] * nits[1] + row[2] * nits[2]).max(0.0), peak()) / paper)
        };
        check(&written(&device, &loaded(Kind::LogPq, false, &identity.texels, 33)), &hdr10, 6e-2, "an HDR10 table that changes nothing");
        let none = vec![[0u16; 4]; 8];
        let log = written(&device, &loaded(Kind::Log, true, &none, 2));
        check(&log, &|l| light_of(logc(l)), 3e-3, "LOG view");
        // Flat: black is lifted, and the brightest light still has room.
        assert!((log[0][0] - 0.0928f32.powf(2.2) * unit).abs() < 1e-3);
        let top = log[log.len() - 1][0] / unit;
        assert!(top > 0.9 && top < 1.0, "{top}");
        check(&written(&device, &loaded(Kind::Raw, true, &none, 2)), &|l| light_of(srgb(l)), 3e-3, "RAW view");
        check(&written(&device, &loaded(Kind::Log, false, &identity.texels, 33)), &|l| light_of(logc(l)), 6e-3, "a LOG table that changes nothing");
        let inverted = crate::postfx::lut_device_tests::cube(33, |c| c.map(|v| 1.0 - v));
        let want = |l| light_of(srgb(l).map(|v| 1.0 - v));
        check(&written(&device, &loaded(Kind::Raw, false, &inverted.texels, 33)), &want, 6e-3, "a RAW table inverting");
    }
}
