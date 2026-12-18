#version 450
#extension GL_EXT_multiview : require

layout(set = 0, binding = 0, std140) uniform Scene {
    mat4 view_proj[2];
    mat4 inv_view_proj[2];
    vec4 eye_pos[2];
    vec4 params;
};

layout(location = 0) in vec3 in_position;
layout(location = 0) out vec3 v_world;

void main() {
    int eye = gl_ViewIndex;
    v_world = in_position;
    gl_Position = view_proj[eye] * vec4(in_position, 1.0);
}
