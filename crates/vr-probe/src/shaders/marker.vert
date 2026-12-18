#version 450
#extension GL_EXT_multiview : require

layout(set = 0, binding = 0, std140) uniform Scene {
    mat4 view_proj[2];
    mat4 inv_view_proj[2];
    vec4 eye_pos[2];
    vec4 params;
};

layout(location = 0) in vec3 in_position;
layout(location = 1) in vec4 in_color;

layout(location = 0) out vec4 v_color;

void main() {
    v_color = in_color;
    gl_Position = view_proj[gl_ViewIndex] * vec4(in_position, 1.0);
}
