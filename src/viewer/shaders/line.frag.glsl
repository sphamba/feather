#version 300 es
precision highp float;
uniform vec4 uColor;
uniform vec4 uClip;
uniform bool uClipOn;
in vec3 vClipPosition;
layout(location = 0) out vec4 color;

void main() {
  if (uClipOn && dot(vClipPosition, uClip.xyz) + uClip.w > 0.0) discard;
  color = uColor;
}
