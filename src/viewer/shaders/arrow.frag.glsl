#version 300 es
precision highp float;
in vec2 vLocal;
flat in float vLength;
layout(location = 0) out vec4 color;

void main() {
  float head = max(vLength - 2.5, 0.0);
  bool shaft = vLocal.x >= 0.0 && vLocal.x <= head && abs(vLocal.y) <= 0.3;
  bool tip = vLocal.x >= head && vLocal.x <= vLength &&
    abs(vLocal.y) <= (vLength - vLocal.x) / 2.5;
  if (!shaft && !tip) discard;
  color = vec4(0.153, 0.278, 0.847, 1.0);
}
