// Escena de demostración para `pantalla --escena`: un vuelo sobre un valle al anochecer.
// Hecha para este proyecto; no copia ningún juego.
cbuffer C : register(b0) { float2 size; float time; float pad; };

float hash(float2 p) { p = frac(p * float2(0.1031, 0.1030)); p += dot(p, p.yx + 33.33); return frac((p.x + p.y) * p.x * 7.13); }
float noise(float2 p) {
    float2 i = floor(p), f = frac(p); f = f * f * (3 - 2 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), f.x), lerp(hash(i + float2(0, 1)), hash(i + 1), f.x), f.y);
}
float road(float z) { return sin(z * 0.045) * 7 + sin(z * 0.021) * 9; }
float ground(float2 p, int n) {
    float h = 0, a = 1; float2 q = p * 0.055;
    for (int i = 0; i < n; i++) { h += a * noise(q); q = mul(float2x2(1.6, 1.2, -1.2, 1.6), q) + 3.7; a *= 0.48; }
    float d = abs(p.x - road(p.y));
    return h * 9.5 * smoothstep(2.5, 26, d) - 1.2 + smoothstep(14, 60, d) * 7;
}
static const float3 SUN = normalize(float3(0.16, 0.085, 1));
float3 sky(float3 d) {
    float up = saturate(d.y), s = saturate(dot(d, SUN));
    float3 c = lerp(float3(1.0, 0.42, 0.17), float3(0.19, 0.17, 0.36), smoothstep(0.0, 0.24, up));
    c = lerp(c, float3(0.025, 0.04, 0.10), smoothstep(0.12, 0.62, up));
    c += float3(1.0, 0.40, 0.12) * (pow(s, 10) * 0.45 + pow(s, 90) * 0.5);
    c = lerp(c, float3(2.8, 2.0, 1.15), smoothstep(0.99905, 0.99935, s));
    float2 g = d.xy / max(d.z, 0.2) * 150; float st = hash(floor(g));
    c += step(0.9965, st) * smoothstep(0.5, 0.1, length(frac(g) - 0.5)) * smoothstep(0.2, 0.5, up) * 0.8;
    return c;
}
float4 vs(uint i : SV_VertexID) : SV_Position { return float4(float2(i >> 1, i & 1) * 4 - 1, 0, 1); }

float4 ps(float4 at : SV_Position) : SV_Target {
    float2 u = (at.xy - size * 0.5) / size.y * float2(1, -1);
    float z = time * 17, x = road(z), turn = (road(z + 14) - x) / 14;
    float3 o = float3(x, 4.6 + sin(time * 0.6) * 0.5, z);
    float roll = -turn * 0.55; u = mul(float2x2(cos(roll), -sin(roll), sin(roll), cos(roll)), u);
    float3 f = normalize(float3(turn * 0.8, -0.075, 1)), r = normalize(cross(float3(0, 1, 0), f)), d = normalize(f * 1.05 + r * u.x + cross(f, r) * u.y);
    float t = 0.3, far = 260, water = d.y < 0 ? -o.y / d.y : far; bool hit = false;
    [loop] for (int i = 0; i < 170 && t < far; i++) {
        float3 p = o + d * t; float h = p.y - ground(p.xz, 5);
        if (h < 0.0025 * t) { hit = true; break; }
        t += h * 0.42 + 0.002 * t;
    }
    float3 c, haze = sky(normalize(float3(d.x, 0.015, d.z)));
    if (water < min(t, far)) {
        t = water; float3 p = o + d * t; float2 w = p.xz * float2(1.5, 0.7) + float2(0, time * 0.8);
        float3 n = normalize(float3(noise(w) - 0.5, 9 + t * 0.12, noise(w + 9) - 0.5)), m = reflect(d, n); m.y = abs(m.y);
        // Las laderas también se reflejan, a grandes rasgos.
        float cover = 0; for (int k = 1; k < 9; k++) { float3 q = p + m * k * k * 0.9; cover = max(cover, smoothstep(-0.4, 0.6, ground(q.xz, 3) - q.y)); }
        c = lerp(sky(m), float3(0.035, 0.035, 0.07), cover) * lerp(0.92, 0.35, pow(saturate(-d.y), 0.6)) + float3(0.0, 0.006, 0.014);
        c += float3(1, 0.5, 0.2) * pow(saturate(dot(m, SUN)), 260) * 1.3 * (1 - cover);
    } else if (hit) {
        float3 p = o + d * t; float e = 0.03 + t * 0.003;
        float3 n = normalize(float3(ground(p.xz - float2(e, 0), 7) - ground(p.xz + float2(e, 0), 7), 2 * e, ground(p.xz - float2(0, e), 7) - ground(p.xz + float2(0, e), 7)));
        float3 rock = lerp(float3(0.10, 0.09, 0.13), float3(0.16, 0.13, 0.15), noise(p.xz * 0.9)), snow = float3(0.62, 0.62, 0.74);
        rock = lerp(rock, float3(0.045, 0.075, 0.07), smoothstep(0.55, 0.85, n.y) * smoothstep(5, 1.5, p.y));
        float3 m = lerp(rock, snow, smoothstep(6.5, 9.5, p.y + noise(p.xz * 0.6) * 2) * smoothstep(0.45, 0.75, n.y));
        float sh = 1; [loop] for (float k = 0.6; k < 22; k *= 1.45) { float3 q = p + normalize(SUN + float3(0, 0.10, 0)) * k; sh = min(sh, 5 * (q.y - ground(q.xz, 4)) / k + 0.5); }
        c = m * (float3(1.9, 0.80, 0.34) * saturate(dot(n, normalize(SUN + float3(0, 0.25, 0)))) * saturate(sh) * 1.7 + float3(0.20, 0.25, 0.46) * (0.45 + 0.55 * n.y));
    } else { c = sky(d); t = far; }
    if (t < far) c = lerp(c, haze * 0.9, 1 - exp(-pow(t / 125, 1.7)));
    c = c / (1 + c * 0.32) * 1.12; c = pow(saturate(c), 0.86);
    c *= 1 - 0.30 * dot(u, u); return float4(c + (hash(at.xy) - 0.5) / 255, 1);
}
