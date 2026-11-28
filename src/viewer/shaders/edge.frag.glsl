#version 300 es
precision highp float;
precision highp int;
in vec2 vLocal;
flat in float vLength;
flat in uint vEntityId;
uniform float uWidth;
uniform highp usampler2D uEntityState;
uniform uint uStateOffset;
uniform bool uXray;
layout(location = 0) out vec4 color;

const vec3 EDGE = vec3(0.3, 0.34, 0.38);

void main() {
  float x = vLocal.x - clamp(vLocal.x, 0.0, vLength);
  float pixels = (sqrt(x * x + vLocal.y * vLocal.y) - 1.0) * 0.5 * uWidth;
  float a = clamp(0.5 - pixels, 0.0, 1.0);
  if (a <= 0.0) discard;
  ivec2 size = textureSize(uEntityState, 0);
  uint index = uStateOffset + vEntityId;
  ivec2 coord = ivec2(int(index % uint(size.x)), int(index / uint(size.x)));
  uint state = texelFetch(uEntityState, coord, 0).r;
  uint baseState = state & 7u;
  bool supportHighlight = (state & 40u) != 0u;
  bool loadHighlight = (state & 16u) != 0u;
  if (uXray && baseState != 1u && baseState != 2u && !supportHighlight && !loadHighlight)
    discard;
  vec3 tint = loadHighlight ? vec3(0.95, 0.45, 0.12)
    : supportHighlight ? ((state & 32u) != 0u ? vec3(0.890, 0.659, 0.106) : vec3(0.118, 0.620, 0.416))
    : baseState == 2u ? vec3(0.95, 0.45, 0.12)
    : baseState == 3u ? vec3(0.118, 0.620, 0.416)
    : baseState == 4u ? vec3(0.890, 0.659, 0.106)
    : vec3(0.2, 0.65, 0.95);
  float opacity = uXray ? 0.35 : 1.0;
  color = vec4((uXray || baseState != 0u ? tint : EDGE) * a * opacity, a * opacity);
}
