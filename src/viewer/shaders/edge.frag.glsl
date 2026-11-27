#version 300 es
precision highp float;
in vec2 vLocal;
flat in float vLength;
uniform float uWidth;
layout(location = 0) out vec4 color;

const vec3 EDGE = vec3(0.3, 0.34, 0.38);

void main() {
  float x = vLocal.x - clamp(vLocal.x, 0.0, vLength);
  float pixels = (sqrt(x * x + vLocal.y * vLocal.y) - 1.0) * 0.5 * uWidth;
  float a = clamp(0.5 - pixels, 0.0, 1.0);
  if (a <= 0.0) discard;
  color = vec4(EDGE * a, a);
}
