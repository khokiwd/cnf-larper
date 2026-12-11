// 53bf43a0abccda0e, compute: postfx:CS_DepthUpscale.
// Full-screen depth upscale (8x8 threads/group): gathers 2x2 depth samples from
// table +0x00 and writes their max to table +0x20, bounded by dims at CBV +0x40.
// Replaces 3x expanded -0.0 FMax fixups with native hardware max().

cbuffer UserData : register(b0, space0) { uint4 ud[2]; };

ByteAddressBuffer table_lists : register(t252, space1);
SamplerState samp0 : register(s0, space0);

static const uint NULL_SLOT = 999999u;
static const uint HEAP_VIEW_SLOT = 606783u;
static const uint MAX_BYTE = 2147483584u;

uint table_entry(uint b) { return table_lists.Load(((ud[1].y + b) >> 5u) << 2u); }

ByteAddressBuffer cbv_view(uint e) { return ResourceDescriptorHeap[min((e >> 31u) != 0u ? HEAP_VIEW_SLOT : e, NULL_SLOT)]; }
uint cbv_base(uint e) { return (e >> 31u) != 0u ? (e << 4u) : 0u; }

[numthreads(8, 8, 1)]
void main(uint3 group : SV_GroupID, uint3 tid : SV_GroupThreadID)
{
    uint2 px = (group.xy << 3u) + tid.xy;
    uint ce = table_entry(64u);
    uint2 dims = cbv_view(ce).Load2(min(cbv_base(ce), MAX_BYTE));
    if (px.x >= dims.x || px.y >= dims.y)
        return;

    float2 uv = (float2(px) + 0.5f) / float2(dims);
    Texture2D<float4> src_depth = ResourceDescriptorHeap[min(table_entry(0u), NULL_SLOT)];
    float4 g = src_depth.GatherRed(samp0, uv);
    float m = max(max(g.x, g.y), max(g.z, g.w));

    RWTexture2D<float4> dst_depth = ResourceDescriptorHeap[min(table_entry(32u), NULL_SLOT)];
    dst_depth[px] = float4(m, m, m, m);
}
