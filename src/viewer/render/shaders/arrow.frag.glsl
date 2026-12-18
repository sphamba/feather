#version 300 es
precision highp float;
in vec2 vLocal;
flat in float vLength;
uniform float uWidth;
uniform float uHeadSize;
uniform float uHeadFraction;
uniform bool uDouble;
uniform vec4 uColor;
layout(location = 0) out vec4 color;

void main() {
  float head = vLength - min(uHeadSize, uHeadFraction * vLength);
  float x = uDouble ? 0.5 * vLength + abs(vLocal.x - 0.5 * vLength) : vLocal.x;
  float y = abs(vLocal.y);
  float shaft = max(max(-x, x - head), y - 0.3);
  float tip = uHeadSize > 0.0
    ? max((uHeadSize * y + x - vLength) / sqrt(uHeadSize * uHeadSize + 1.0), head - x)
    : shaft;
  float alpha = clamp(0.5 - 0.5 * uWidth * min(shaft, tip), 0.0, 1.0);
  if (alpha <= 0.0) discard;
  color = uColor * alpha;
}
