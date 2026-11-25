#version 300 es
layout(location = 0) in vec3 position;
uniform mat4 uView;
uniform mat4 uProj;

void main() {
  gl_Position = uProj * uView * vec4(position, 1.0);
}
