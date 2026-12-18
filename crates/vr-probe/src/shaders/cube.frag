#version 450
#extension GL_EXT_multiview : require

layout(set = 0, binding = 0, std140) uniform Scene {
    mat4 view_proj[2];
    mat4 inv_view_proj[2];
    vec4 eye_pos[2];
    vec4 params;
};

layout(location = 0) in vec3 v_normal;
layout(location = 1) in vec3 v_world;
layout(location = 2) in vec4 v_color;
layout(location = 0) out vec4 out_color;

void main() {
    vec3 n = normalize(v_normal);
    vec3 light_dir = normalize(vec3(0.4, 0.85, 0.35));
    float diffuse = max(dot(n, light_dir), 0.0);

    vec3 view_dir = normalize(eye_pos[gl_ViewIndex].xyz - v_world);
    vec3 half_dir = normalize(light_dir + view_dir);
    float spec = pow(max(dot(n, half_dir), 0.0), 32.0) * 0.35;

    vec3 ambient = vec3(0.18, 0.20, 0.26);
    vec3 color = v_color.rgb * (ambient + diffuse * 0.85) + vec3(spec);
    out_color = vec4(color, 1.0);
}
