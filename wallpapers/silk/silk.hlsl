// Silk: slowly folding gradient waves.
//
// LiveWall shader convention: implement `float4 mainImage(float2 fragCoord)`.
// Available: iResolution (xyz), iTime, iTimeDelta, iFrame, iDate.

float4 mainImage(float2 fragCoord)
{
    float2 uv = fragCoord / iResolution.xy;
    float2 p = (fragCoord - 0.5 * iResolution.xy) / iResolution.y;
    float t = iTime * 0.12;

    // Domain warping folds the plane like fabric.
    float2 q = p;
    [unroll]
    for (int i = 1; i < 6; i++)
    {
        float fi = (float)i;
        q.x += 0.35 / fi * sin(fi * 2.1 * q.y + t * 1.3 + 0.3 * fi);
        q.y += 0.30 / fi * cos(fi * 1.7 * q.x + t * 1.1 + 0.5 * fi);
    }

    float v = 0.5 + 0.5 * sin(q.x * 2.4 + q.y * 1.6);
    float w = 0.5 + 0.5 * cos(q.y * 3.1 - q.x * 0.7 + t);
    float3 deep = float3(0.07, 0.10, 0.32);
    float3 violet = float3(0.36, 0.25, 0.85);
    float3 rose = float3(0.96, 0.45, 0.62);
    float3 colour = lerp(deep, violet, v);
    colour = lerp(colour, rose, w * w * 0.55);

    // Soft sheen along the folds.
    float sheen = pow(saturate(1.0 - abs(sin(q.x * 3.0 + q.y * 2.0 + t * 2.0))), 6.0);
    colour += sheen * 0.12;

    // Gentle vignette.
    float2 centered = uv - 0.5;
    colour *= 1.0 - 0.7 * dot(centered, centered);
    return float4(colour, 1.0);
}
