#version 300 es
precision highp float;
in vec2 vLocal;
flat in float vLength;
layout(location = 0) out vec4 color;

void main() {
  float x = vLocal.x - clamp(vLocal.x, 0.0, vLength);
  if (x * x + vLocal.y * vLocal.y > 1.0) discard;
  color = vec4(0.16, 0.18, 0.21, 1.0);
}
