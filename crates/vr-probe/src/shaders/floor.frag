#version 450
#extension GL_EXT_multiview : require

layout(set = 0, binding = 0, std140) uniform Scene {
    mat4 view_proj[2];
    mat4 inv_view_proj[2];
    vec4 eye_pos[2];
    vec4 params;
};

layout(location = 0) in vec3 v_world;
layout(location = 0) out vec4 out_color;

void main() {
    vec2 p = v_world.xz;

    // 1 m grid, anti-aliased by screen-space derivatives.
    vec2 grid = abs(fract(p - 0.5) - 0.5) / max(fwidth(p), vec2(1e-5));
    float minor = 1.0 - min(min(grid.x, grid.y), 1.0);

    // Every 5 m a brighter major line.
    vec2 p5 = p / 5.0;
    vec2 grid5 = abs(fract(p5 - 0.5) - 0.5) / max(fwidth(p5), vec2(1e-5));
    float major = 1.0 - min(min(grid5.x, grid5.y), 1.0);

    float dist = length(p - eye_pos[gl_ViewIndex].xz);
    float fade = 1.0 - smoothstep(5.0, 22.0, dist);

    vec3 base = vec3(0.055, 0.065, 0.085);
    vec3 minor_col = vec3(0.18, 0.34, 0.44);
    vec3 major_col = vec3(0.30, 0.72, 0.92);
    vec3 color = mix(base, minor_col, minor * 0.55 * fade);
    color = mix(color, major_col, major * 0.85 * fade);

    out_color = vec4(color, 1.0);
}
