// Aurora: northern lights drifting over a starry mountain ridge.
//
// LiveWall shader convention: implement `float4 mainImage(float2 fragCoord)`.
// Available: iResolution (xyz), iTime, iTimeDelta, iFrame, iDate.
// fragCoord has its origin in the bottom-left corner, like ShaderToy.

float hash21(float2 p)
{
    p = frac(p * float2(123.34, 456.21));
    p += dot(p, p + 45.32);
    return frac(p.x * p.y);
}

float valueNoise(float2 p)
{
    float2 i = floor(p);
    float2 f = frac(p);
    float2 u = f * f * (3.0 - 2.0 * f);
    float a = hash21(i);
    float b = hash21(i + float2(1.0, 0.0));
    float c = hash21(i + float2(0.0, 1.0));
    float d = hash21(i + float2(1.0, 1.0));
    return lerp(lerp(a, b, u.x), lerp(c, d, u.x), u.y);
}

float fbm(float2 p)
{
    float value = 0.0;
    float amplitude = 0.5;
    [unroll]
    for (int i = 0; i < 5; i++)
    {
        value += amplitude * valueNoise(p);
        p = p * 2.03 + float2(17.1, 9.2);
        amplitude *= 0.5;
    }
    return value;
}

float4 mainImage(float2 fragCoord)
{
    float2 uv = fragCoord / iResolution.xy;
    float aspect = iResolution.x / iResolution.y;
    float t = iTime * 0.05;

    // Night sky, brighter towards the horizon.
    float3 sky = lerp(float3(0.03, 0.07, 0.13), float3(0.005, 0.01, 0.04), uv.y);

    // Twinkling stars.
    float2 starUv = float2(uv.x * aspect, uv.y) * 180.0;
    float2 cell = floor(starUv);
    float seed = hash21(cell);
    float2 offset = frac(starUv) - 0.5;
    float twinkle = 0.6 + 0.4 * sin(iTime * (1.0 + seed * 3.0) + seed * 40.0);
    float stars = step(0.985, seed) * smoothstep(0.3, 0.0, length(offset)) * twinkle
                * smoothstep(0.25, 0.7, uv.y);

    // Three curtains of light.
    float3 aurora = float3(0.0, 0.0, 0.0);
    [unroll]
    for (int band = 0; band < 3; band++)
    {
        float fb = (float)band;
        float x = uv.x * aspect * (1.2 + fb * 0.35);
        float center = 0.52 + 0.11 * fb
                     + 0.07 * sin(x * 1.3 + t * 6.0 + fb * 2.0)
                     + 0.12 * (fbm(float2(x * 0.8, t * 2.0 + fb)) - 0.5);
        float d = uv.y - center;
        float shape = lerp(exp(d * 40.0), exp(-d * 5.0), step(0.0, d));
        float rays = 0.45 + 0.55 * fbm(float2(x * 7.0, t * 3.0 + fb * 3.0));
        float3 tint = lerp(float3(0.10, 0.95, 0.55), float3(0.50, 0.35, 1.00), saturate(d * 3.5 + 0.3 * fb));
        aurora += tint * shape * rays * (0.55 - 0.12 * fb);
    }

    // Mountain ridge silhouette.
    float ridge = 0.10 + 0.07 * fbm(float2(uv.x * aspect * 1.8, 3.7));
    float mountain = smoothstep(ridge + 0.002, ridge - 0.002, uv.y);

    float3 colour = sky + aurora * 0.9 + stars;
    colour = lerp(colour, float3(0.004, 0.008, 0.016), mountain);
    colour = 1.0 - exp(-colour * 1.5);
    return float4(colour, 1.0);
}
