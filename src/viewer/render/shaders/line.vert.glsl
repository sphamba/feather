#version 300 es
layout(location = 0) in vec3 position;
layout(location = 3) in vec3 displacement;
uniform mat4 uView;
uniform mat4 uProj;
uniform float uDeformation;
out vec3 vClipPosition;

void main() {
  vClipPosition = position + uDeformation * displacement;
  gl_Position = uProj * uView * vec4(vClipPosition, 1.0);
}
