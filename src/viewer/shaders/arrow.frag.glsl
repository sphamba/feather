#version 300 es
precision highp float;
in vec2 vLocal;
flat in float vLength;
uniform float uHeadSize;
uniform float uHeadFraction;
uniform vec4 uColor;
layout(location = 0) out vec4 color;

void main() {
  float head = vLength - min(uHeadSize, uHeadFraction * vLength);
  bool shaft = vLocal.x >= 0.0 && vLocal.x <= head && abs(vLocal.y) <= 0.3;
  bool tip = uHeadSize > 0.0 && vLocal.x >= head && vLocal.x <= vLength &&
    abs(vLocal.y) <= (vLength - vLocal.x) / uHeadSize;
  if (!shaft && !tip) discard;
  color = uColor;
}
