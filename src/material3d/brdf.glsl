// Shared by the world material and the Breakout impostors. All lighting
// math is linear. Evaluate a Schlick Fresnel, GGX NDF and the correlated
// Smith masking / shadowing term. Roughness is perceptual.
const float PI = 3.14159265;

vec3 linearize(vec3 c) {
    return c * (c * (c * 0.305306 + 0.682171) + 0.012523);
}

vec3 film(vec3 c) {
    c = max(c, vec3(0.0));
    return pow(clamp((c * (2.51 * c + 0.03)) /
        (c * (2.43 * c + 0.59) + 0.14), 0.0, 1.0), vec3(1.0 / 2.2));
}

vec3 direct(vec3 n, vec3 v, vec3 l, vec3 base, float metal, float rough) {
    float nl = max(dot(n,l), 0.0);
    float nv = max(dot(n,v), 0.001);
    vec3 h = normalize(v+l);
    float nh = max(dot(n,h), 0.0);
    float vh = clamp(dot(v,h), 0.0, 1.0);
    float a = rough * rough;
    float a2 = a * a;
    float dn = nh * nh * (a2 - 1.0) + 1.0;
    float D = a2 / (PI * dn * dn);
    float gv = nl * sqrt(nv * nv * (1.0 - a2) + a2);
    float gl = nv * sqrt(nl * nl * (1.0 - a2) + a2);
    float vis = 0.5 / max(gv + gl, 0.0001);
    vec3 f0 = mix(vec3(0.04), base, metal);
    vec3 f = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
    return nl * ((1.0 - metal) * base * (1.0 - f) / PI + D * vis * f);
}

// Split-sum specular IBL approximation (Lazarov's analytic DFG fit).
vec3 indirect(vec3 n, vec3 v, vec3 base, float metal, float rough, vec3 sky, vec3 sun) {
    vec3 r = reflect(-v, n);
    float nv = clamp(dot(n, v), 0.0, 1.0);
    vec4 k = rough * vec4(-1.0, -0.0275, -0.572, 0.022) + vec4(1.0, 0.0425, 1.04, -0.04);
    float bias = min(k.x * k.x, exp2(-9.28 * nv)) * k.x + k.y;
    vec2 ab = vec2(-1.04, 1.04) * bias + k.zw;
    vec3 spec = max(mix(vec3(0.04), base, metal) * ab.x + ab.y, vec3(0.0));
    float blur = 0.035 + 0.65 * rough * rough;
    vec3 env = mix(0.06 * sky, sky, smoothstep(-0.1 - blur, 0.2 + blur, r.y));
    // Angularly prefiltered horizon and high, rectangular light sources.
    env += sun * exp2(-abs(r.y - 0.08) / blur) * (1.0 - rough);
    env += sky * 2.2 * exp2(-abs(r.x + 0.64) / blur) * (1.0 - rough);
    env += sun * 1.25 * exp2(-abs(r.y - 0.64) / blur) * (1.0 - rough);
    return (sky * (0.15 + 0.3 * n.y) + 0.11) * base * (1.0 - metal)
        + spec * env;
}
