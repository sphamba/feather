#version 300 es
precision highp float;
precision highp int;
in vec2 vLocal;
flat in uint vEntityId;
uniform highp usampler2D uEntityState;
uniform uint uStateOffset;
layout(location = 0) out vec4 color;

void main() {
  if (dot(vLocal, vLocal) > 1.0) discard;
  ivec2 size = textureSize(uEntityState, 0);
  uint index = uStateOffset + vEntityId;
  ivec2 coord = ivec2(int(index % uint(size.x)), int(index / uint(size.x)));
  uint state = texelFetch(uEntityState, coord, 0).r;
  vec3 tint = state == 2u ? vec3(0.95, 0.45, 0.12)
    : state == 3u ? vec3(0.118, 0.620, 0.416)
    : state == 4u ? vec3(0.890, 0.659, 0.106)
    : vec3(0.2, 0.65, 0.95);
  color = vec4(state == 0u ? vec3(0.3, 0.34, 0.38) : tint, 1.0);
}
