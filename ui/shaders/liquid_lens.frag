#version 440

layout(location = 0) in vec2 qt_TexCoord0;
layout(location = 0) out vec4 fragColor;

layout(std140, binding = 0) uniform buf {
    mat4 qt_Matrix;
    float qt_Opacity;
    vec2 itemSize;
    float cornerRadius;
    float refractStrength;
    float dispersion;
    float rimThickness;
    float glassAlpha;
    float isDark;
    vec4 tintColor;
    vec4 accentColor;
    vec2 uvOffset;
    vec2 uvScale;
    float verticalDamp;
};

layout(binding = 1) uniform sampler2D source;

float sdRoundedBox(vec2 p, vec2 b, float r) {
    vec2 q = abs(p) - b + vec2(r);
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - r;
}

vec2 sdGrad(vec2 p, vec2 b, float r) {
    const float eps = 0.65;
    float dx = sdRoundedBox(p + vec2(eps, 0.0), b, r) - sdRoundedBox(p - vec2(eps, 0.0), b, r);
    float dy = sdRoundedBox(p + vec2(0.0, eps), b, r) - sdRoundedBox(p - vec2(0.0, eps), b, r);
    vec2 g = vec2(dx, dy);
    float len = length(g);
    return len > 1e-4 ? g / len : vec2(0.0, -1.0);
}

vec3 sampleOverBase(vec2 uv, vec3 baseGlass, out float alphaOut) {
    vec4 s = texture(source, uv);
    alphaOut = s.a;
    vec3 straight = s.a > 0.002 ? (s.rgb / s.a) : baseGlass;
    return mix(baseGlass, straight, s.a);
}

void main() {
    vec2 size = max(itemSize, vec2(2.0));
    vec2 halfSize = size * 0.5;
    float r = clamp(cornerRadius, 1.0, min(halfSize.x, halfSize.y));
    vec2 p = (qt_TexCoord0 - 0.5) * size;

    float d = sdRoundedBox(p, halfSize - vec2(0.5), max(1.0, r - 0.5));
    float mask = 1.0 - smoothstep(-0.75, 0.75, d);
    if (mask <= 0.001) {
        fragColor = vec4(0.0);
        return;
    }

    vec2 n = sdGrad(p, halfSize - vec2(0.5), max(1.0, r - 0.5));
    float edgeDist = max(0.0, -d);
    float rimW = max(3.0, rimThickness);

    // Shu Ding (shuding/liquid-glass) double-smoothstep SDF optical refraction profile:
    // Center stays razor-sharp (warp = 0); near the curved glass bevel, displacement curves
    // nonlinearly inward (warp -> 1), physically bending & stretching underlying shapes around the rim!
    float normEdge = clamp(edgeDist / rimW, 0.0, 1.0);
    float disp = smoothstep(0.0, 1.0, normEdge);
    float scaled = smoothstep(0.0, 1.0, disp);
    float warp = 1.0 - scaled;

    // Combine normal displacement with subtle radial dome contraction (exact liquid-glass lens curve)
    vec2 dir = vec2(n.x, n.y * clamp(verticalDamp, 0.25, 1.0));
    vec2 refrPx = dir * (warp * refractStrength);

    // Subtle convex magnification near the center (1.03x)
    vec2 centerPull = (qt_TexCoord0 - 0.5) * (-0.028 * (1.0 - warp * 0.6));

    vec2 baseUv = uvOffset + (qt_TexCoord0 + centerPull) * uvScale;
    vec2 refrUv = (refrPx / size) * uvScale;

    // Physical RGB chromatic dispersion along the curved refractive rim
    float cDisp = dispersion * (0.25 + 0.75 * warp);
    vec2 uvR = clamp(baseUv - refrUv * (1.0 - cDisp), vec2(0.001), vec2(0.999));
    vec2 uvG = clamp(baseUv - refrUv,                 vec2(0.001), vec2(0.999));
    vec2 uvB = clamp(baseUv - refrUv * (1.0 + cDisp), vec2(0.001), vec2(0.999));

    vec3 baseGlass = tintColor.rgb;
    float aR, aG, aB;
    vec3 cR = sampleOverBase(uvR, baseGlass, aR);
    vec3 cG = sampleOverBase(uvG, baseGlass, aG);
    vec3 cB = sampleOverBase(uvB, baseGlass, aB);

    vec3 refractedRgb = vec3(cR.r, cG.g, cB.b);
    float refractedA = max(aG, max(aR, aB));

    // Shu Ding optical glass clarity boost: contrast(1.12) brightness(1.04) saturate(1.14)
    // (crystal-clear liquid glass instead of washed-out milky fog!)
    refractedRgb = (refractedRgb - 0.5) * (isDark > 0.5 ? 1.10 : 1.14) + 0.5;
    refractedRgb *= (isDark > 0.5 ? 1.06 : 1.04);
    float luma = dot(refractedRgb, vec3(0.299, 0.587, 0.114));
    refractedRgb = mix(vec3(luma), refractedRgb, 1.15);
    refractedRgb = clamp(refractedRgb, 0.0, 1.0);

    // Ultra-clean crystal tint (keeps transparency high while tinting subtly)
    vec3 bodyRgb = mix(refractedRgb, tintColor.rgb, clamp(glassAlpha, 0.0, 0.85));

    // Subtle inset concave glass shadow along bottom rim (echoes shuding inset 0 -10px 25px)
    float insetBot = smoothstep(rimW * 1.15, 0.0, edgeDist) * max(0.0, n.y);
    bodyRgb *= (1.0 - insetBot * (isDark > 0.5 ? 0.24 : 0.10));

    // Delicate top-edge dome light crescent (confined strictly to upper bevel, zero muddy wash)
    float topBevel = smoothstep(rimW * 0.95, 0.0, edgeDist) * max(0.0, -n.y);
    bodyRgb = mix(bodyRgb, vec3(1.0), topBevel * (isDark > 0.5 ? 0.18 : 0.42));

    // Subtle chromatic caustic glint inside the curved rim
    float rimBand = smoothstep(0.15, 0.95, warp);
    float sideEdge = abs(n.x);
    vec3 prismCol = mix(vec3(0.42, 0.82, 1.0), accentColor.rgb, 0.45);
    bodyRgb = mix(bodyRgb, prismCol, rimBand * sideEdge * (isDark > 0.5 ? 0.18 : 0.14));

    // Crisp Apple / Shu Ding Fresnel specular rim highlight (1.8px sharp glass edge)
    float outerEdge = smoothstep(1.9, 0.0, edgeDist);
    float diagTL = max(0.0, dot(n, normalize(vec2(-0.70, -0.71))));
    float diagBR = max(0.0, dot(n, normalize(vec2(0.70, 0.71))));
    float rimSpec = outerEdge * clamp(0.24 + 0.76 * pow(diagTL, 1.25) + 0.58 * pow(diagBR, 1.45), 0.0, 1.0);
    bodyRgb = mix(bodyRgb, vec3(1.0), rimSpec * (isDark > 0.5 ? 0.76 : 0.98));

    float outAlpha = clamp(max(refractedA, max(glassAlpha, rimSpec * 0.92)), 0.0, 1.0) * mask * qt_Opacity;
    fragColor = vec4(bodyRgb * outAlpha, outAlpha);
}
