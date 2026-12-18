#version 450
#extension GL_EXT_multiview : require

layout(set = 0, binding = 0, std140) uniform Scene {
    mat4 view_proj[2];
    mat4 inv_view_proj[2];
    vec4 eye_pos[2];
    vec4 params;
};

layout(location = 0) in vec2 v_ndc;
layout(location = 0) out vec4 out_color;

void main() {
    int eye = gl_ViewIndex;
    vec4 far_h = inv_view_proj[eye] * vec4(v_ndc, 1.0, 1.0);
    vec3 dir = normalize(far_h.xyz / far_h.w - eye_pos[eye].xyz);

    float h = clamp(dir.y, -1.0, 1.0);
    vec3 zenith = vec3(0.025, 0.055, 0.14);
    vec3 horizon = vec3(0.32, 0.42, 0.62);
    vec3 nadir = vec3(0.035, 0.03, 0.05);
    vec3 color = h >= 0.0
        ? mix(horizon, zenith, pow(h, 0.55))
        : mix(horizon * 0.45, nadir, pow(-h, 0.5));

    // Warm glow near the horizon ahead of the viewer.
    vec3 sun_dir = normalize(vec3(-0.30, 0.22, -1.0));
    float glow = pow(max(dot(dir, sun_dir), 0.0), 32.0);
    color += vec3(1.0, 0.72, 0.42) * glow * 0.35;

    out_color = vec4(color, 1.0);
}
