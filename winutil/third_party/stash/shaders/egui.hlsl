// The same sums as egui's own OpenGL shaders, so that the picture is the same. Compiled ahead with Windows' own compiler, by
// `cargo run -p popup --example shaders`, as every program would otherwise have to load that.
cbuffer Screen : register(b0) {
    // In points.
    float2 size;
    // In dots.
    float high;
    float unused;
};

Texture2D picture : register(t0);
SamplerState how : register(s0);

struct Dot {
    float4 at : SV_Position;
    float4 colour : COLOR0;
    float2 uv : TEXCOORD0;
};

Dot corner(float2 at : POSITION, float2 uv : TEXCOORD0, float4 colour : COLOR0) {
    Dot dot;
    dot.at = float4(2.0 * at.x / size.x - 1.0, 1.0 - 2.0 * at.y / size.y, 0.0, 1.0);
    dot.colour = colour;
    dot.uv = uv;
    return dot;
}

float4 fill(Dot dot) : SV_Target {
    float4 colour = dot.colour * picture.Sample(how, dot.uv);
    // A little noise against stripes in soft shadows. OpenGL counts its rows from the bottom.
    float noise = frac(52.9829189 * frac(0.06711056 * dot.at.x + 0.00583715 * (high - dot.at.y)));
    colour.rgb += (noise - 0.5) * 0.95 / 255.0;
    return colour;
}
