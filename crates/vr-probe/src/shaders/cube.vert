#version 450
#extension GL_EXT_multiview : require

layout(set = 0, binding = 0, std140) uniform Scene {
    mat4 view_proj[2];
    mat4 inv_view_proj[2];
    vec4 eye_pos[2];
    vec4 params;
};

layout(location = 0) in vec3 in_local;
layout(location = 1) in vec3 in_normal;
layout(location = 2) in vec3 in_center;
layout(location = 3) in float in_phase;
layout(location = 4) in float in_scale;
layout(location = 5) in vec4 in_color;

layout(location = 0) out vec3 v_normal;
layout(location = 1) out vec3 v_world;
layout(location = 2) out vec4 v_color;

void main() {
    float t = params.x;
    float spin = t * 0.6 + in_phase;
    float cs = cos(spin);
    float sn = sin(spin);
    float tilt = sin(t * 0.37 + in_phase * 1.7) * 0.25;
    float ct = cos(tilt);
    float st = sin(tilt);

    vec3 p = in_local * in_scale;
    vec3 n = in_normal;

    // Tilt around X.
    p = vec3(p.x, p.y * ct - p.z * st, p.y * st + p.z * ct);
    n = vec3(n.x, n.y * ct - n.z * st, n.y * st + n.z * ct);

    // Spin around Y.
    p = vec3(p.x * cs + p.z * sn, p.y, -p.x * sn + p.z * cs);
    n = vec3(n.x * cs + n.z * sn, n.y, -n.x * sn + n.z * cs);

    // Gentle vertical bob.
    vec3 world = in_center + p;
    world.y += sin(t * 0.9 + in_phase) * 0.12;

    v_normal = n;
    v_world = world;
    v_color = in_color;
    gl_Position = view_proj[gl_ViewIndex] * vec4(world, 1.0);
}
