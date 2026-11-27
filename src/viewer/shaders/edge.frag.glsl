#version 300 es
precision highp float;
precision highp int;
in vec2 vLocal;
flat in float vLength;
flat in uint vEntityId;
uniform float uWidth;
uniform highp usampler2D uEntityState;
uniform uint uStateOffset;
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
  vec3 tint = state == 2u ? vec3(0.95, 0.45, 0.12)
    : state == 3u ? vec3(0.118, 0.620, 0.416)
    : state == 4u ? vec3(0.890, 0.659, 0.106)
    : vec3(0.2, 0.65, 0.95);
  color = vec4((state == 0u ? EDGE : tint) * a, a);
}
