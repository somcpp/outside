// Every particle, snowdrift and wash of light is one instanced quad; `kind`
// picks how it is shaded. Output is premultiplied alpha.
cbuffer C : register(b0) { float2 res; float time; float pad; };
struct I { float2 p; float2 s; float rot; float kind; float seed; float extra; float4 c; };
StructuredBuffer<I> items : register(t0);
struct V {
    float4 pos : SV_Position; float2 q : Q; nointerpolation float2 px : PX;
    nointerpolation float kind : K; nointerpolation float seed : S; nointerpolation float extra : E; nointerpolation float4 c : C;
};

V vs(uint v : SV_VertexID, uint i : SV_InstanceID) {
    I a = items[i];
    float2 q = float2(v & 1, v >> 1) * 2 - 1, o = q * a.s;
    float s, c; sincos(a.rot, s, c);
    float2 p = a.p + float2(o.x * c - o.y * s, o.x * s + o.y * c);
    V r;
    r.pos = float4(p.x / res.x * 2 - 1, 1 - p.y / res.y * 2, 0, 1);
    r.q = q; r.px = a.s; r.kind = a.kind; r.seed = a.seed; r.extra = a.extra; r.c = a.c;
    return r;
}

float hash(float2 p) { p = frac(p * float2(123.34, 456.21)); p += dot(p, p + 45.32); return frac(p.x * p.y); }
float noise(float2 p) {
    float2 i = floor(p), f = frac(p); f = f * f * (3 - 2 * f);
    return lerp(lerp(hash(i), hash(i + float2(1, 0)), f.x), lerp(hash(i + float2(0, 1)), hash(i + 1), f.x), f.y);
}
float fbm(float2 p) { return noise(p) * .5 + noise(p * 2.03 + 3.1) * .25 + noise(p * 4.1 + 7.7) * .125; }

// Distance to the nearest edge between random cells.
float facets(float2 p) {
    float2 g = floor(p), f = frac(p); float a = 9, b = 9;
    for (int y = -1; y <= 1; y++) for (int x = -1; x <= 1; x++) {
        float2 o = float2(x, y), c = o + float2(hash(g + o), hash(g + o + 57.3)) - f;
        float d = dot(c, c);
        if (d < a) { b = a; a = d; } else if (d < b) b = d;
    }
    return sqrt(b) - sqrt(a);
}

// White on white would vanish, so snow carries a faint blue-grey shadow.
float4 snow(float core, float halo, float4 c) {
    float sh = halo * .40 * (1 - core);
    return float4(c.rgb * core + float3(.20, .27, .42) * sh, core + sh) * c.a;
}

float seg(float2 p, float2 a, float2 b, float ra, float rb) {
    float2 v = b - a; float t = saturate(dot(p - a, v) / dot(v, v));
    return length(p - a - v * t) - lerp(ra, rb, t);
}
void over(inout float4 o, float3 c, float dist, float px) { float a = smoothstep(px, -px, dist); o = float4(c * a, a) + o * (1 - a); }

// What makes it a snowman. Units are the bottom ball's radius; the ground is y = 0 and up is negative.
float4 dress(float2 p, float px, float seed) {
    float4 o = 0; px *= .75;
    float3 twig = float3(.40, .36, .33), coral = float3(.85, .44, .30), dark = float3(.13, .12, .12);
    float w = .022;
    over(o, twig, min(seg(p, float2(-.58, -2.46), float2(-.97, -2.83), w * 1.4, w), min(seg(p, float2(-.82, -2.69), float2(-1.03, -2.66), w, w * .7), seg(p, float2(-.84, -2.71), float2(-.83, -2.92), w, w * .7))), px);
    over(o, twig, min(seg(p, float2(.58, -2.48), float2(.97, -2.84), w * 1.4, w), min(seg(p, float2(.83, -2.71), float2(1.05, -2.70), w, w * .7), seg(p, float2(.84, -2.72), float2(.80, -2.93), w, w * .7))), px);
    // Scarf: a sagging band and a loose end.
    float2 b = p - float2(.01, -2.86 + .10 * (1 - 6 * p.x * p.x));
    float fold = (noise(p * 9 + seed * 5) - .5) * .10;
    over(o, coral * .88 + fold, seg(p, float2(.17, -2.76), float2(.25, -2.32), .10, .125), px);
    over(o, coral + fold, max(abs(b.x) - .415, abs(b.y) - .098) - .015, px);
    // Face, turned a little to the right, with a slow blink.
    float blink = 1 - .9 * smoothstep(.985, .995, sin(time * .9 + seed * 6));
    float2 e1 = p - float2(-.05, -3.42), e2 = p - float2(.19, -3.42);
    over(o, dark, (min(length(e1 / float2(1, blink)), length(e2 / float2(1, blink))) - .048) * blink, px);
    over(o, float3(.90, .50, .27), seg(p, float2(.09, -3.27), float2(.43, -3.32), .062, .012), px);
    return o;
}

float4 ps(V i) : SV_Target {
    float2 q = i.q; float d = length(q); int k = (int)(i.kind + .5);
    if (k == 0) return snow(smoothstep(.85, .10, d), smoothstep(1, .4, d), i.c);          // soft flake
    if (k == 1) {                                                                          // snowball, like torn paper; extra is how far it has rolled
        float s, c; sincos(i.extra, s, c);
        float2 t = float2(q.x * c + q.y * s, q.y * c - q.x * s);
        float edge = .965 + .05 * (noise(t * 3.3 + i.seed * 31) - .5) + .02 * (noise(t * 11 + i.seed * 17) - .5);
        float a = smoothstep(edge, edge - 1.5 / i.px.x, d);
        float grain = (noise(t * i.px.x * .42 + i.seed * 9) - .5) * .045 + (fbm(t * 2.6 + i.seed * 20) - .44) * .09;
        float shade = smoothstep(.15, 1.25, d + dot(q, float2(.30, .38)));
        float3 col = lerp(float3(.945, .940, .925), float3(.80, .81, .83), shade * .75) + grain;
        return float4(col * a, a) * i.c.a;
    }
    if (k == 10) return dress(q * 1.15 + float2(0, -2.8), 1.15 / i.px.x, i.seed) * i.extra * i.c.a;
    if (k == 2) {                                                                          // rain streak or shooting star
        float a = smoothstep(1, .1, abs(q.x)) * smoothstep(-1, .7, q.y) * smoothstep(1, .92, q.y) * i.c.a;
        return float4(i.c.rgb * a, a);
    }
    if (k == 3) return float4(i.c.rgb * i.c.a, i.c.a);                                     // wash over the screen
    if (k == 4) {                                                                          // drifting fog
        float n = fbm(q * 1.6 + i.seed * 9 + time * .02);
        float a = smoothstep(1, 0, d) * smoothstep(.15, .7, n) * i.c.a;
        return float4(i.c.rgb * a, a);
    }
    if (k == 5) {                                                                          // slice of a snowdrift; seed and extra are its edge heights
        float t = lerp(i.seed, i.extra, q.x * .5 + .5), up = (1 - q.y) * i.px.y;
        float a = saturate(t - up + .5) * saturate(t * 1.4);
        float under = saturate(up / max(t, 1));
        float3 c = lerp(float3(.80, .81, .84), float3(.945, .940, .925), smoothstep(0, .8, under)) + (noise(i.pos.xy * .45) - .5) * .05;
        float sh = saturate(t - up + 2.5) * saturate(t) * .16 * (1 - a);
        return float4(c * a + float3(.2, .27, .42) * sh, a + sh) * i.c.a;
    }
    if (k == 6) {                                                                          // frost creeping in from the edges
        float2 p = q * res / res.y, e = (1 - abs(q)) * res / res.y;
        float corner = e.x * e.y / (e.x + e.y + .02) * 2.4;
        float n = fbm(p * 5) * .7 + fbm(p * 19) * .3;
        float grow = i.extra * .27 - corner + (n - .42) * .55 * i.extra;
        float a = smoothstep(0, .34, grow);
        // Ice crystals: straight-edged cells, finer towards the melting edge.
        float2 bend = p + .05 * float2(fbm(p * 6), fbm(p * 6 + 9));
        float ice = .55 * smoothstep(.10, 0, facets(bend * 13)) + .45 * smoothstep(.12, 0, facets(bend * 31 + 4));
        a *= (.34 + .30 * n + .42 * ice * smoothstep(.0, .5, grow + .25)) * i.c.a;
        return float4(i.c.rgb * a, a);
    }
    if (k == 7) {                                                                          // leaf or petal, turning as it falls
        float turn = abs(cos(time * 1.7 + i.seed * 40)) * .75 + .25;
        float2 e = float2(q.x / turn, q.y);
        float w = .62 * (1 - e.y * e.y) * (1 - .35 * e.y * i.extra), a = smoothstep(0, .12, w - abs(e.x)) * i.c.a;
        float3 c = i.c.rgb * (.82 + .25 * turn) * (1 - .25 * i.extra * smoothstep(.09, .0, abs(e.x)));
        return float4(c * a, a);
    }
    if (k == 8) {                                                                          // droplet on the glass
        float a = smoothstep(1, .86, d);
        float rim = smoothstep(.45, 1, d), shine = smoothstep(.34, .05, length(q - float2(-.34, -.42)));
        float low = smoothstep(.1, .9, q.y) * .30;
        float3 c = lerp(float3(.10, .14, .22), float3(.9, .95, 1), saturate(shine + low));
        float o = a * saturate(.05 + rim * .30 + shine * .75 + low) * i.c.a;
        return float4(c * o, o);
    }
    float g = pow(saturate(1 - d), 2.5) * .55 + smoothstep(.22, .08, d);                   // glow: fireflies
    return float4(i.c.rgb * g, g * .55) * i.c.a;
}
