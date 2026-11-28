#version 300 es
precision highp float;
in vec2 vLocal;
flat in float vLength;
uniform float uHeadSize;
uniform vec4 uColor;
layout(location = 0) out vec4 color;

void main() {
  float head = max(vLength - uHeadSize, 0.0);
  float shaftWidth = uHeadSize > 0.0 ? 0.3 : 1.0;
  bool shaft = vLocal.x >= 0.0 && vLocal.x <= head && abs(vLocal.y) <= shaftWidth;
  bool tip = uHeadSize > 0.0 && vLocal.x >= head && vLocal.x <= vLength &&
    abs(vLocal.y) <= (vLength - vLocal.x) / uHeadSize;
  if (!shaft && !tip) discard;
  color = uColor;
}
