#version 300 es
layout(location = 0) in vec3 position;
uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uViewport;
uniform float uWidth;
uniform float uPickOffset;
uniform float uHotWidth;
uniform bool uSizeByState;
uniform highp usampler2D uEntityState;
uniform uint uStateOffset;
out vec2 vLocal;
flat out uint vEntityId;

const vec2 CORNERS[6] = vec2[6](
  vec2(-1, -1), vec2(1, -1), vec2(1, 1),
  vec2(-1, -1), vec2(1, 1), vec2(-1, 1)
);

void main() {
  vec4 p = uProj * uView * vec4(position, 1.0);
  vec2 corner = CORNERS[gl_VertexID];
  float width = uWidth;
  if (uSizeByState) {
    ivec2 size = textureSize(uEntityState, 0);
    uint index = uStateOffset + uint(gl_InstanceID);
    ivec2 coord = ivec2(int(index % uint(size.x)), int(index / uint(size.x)));
    uint state = texelFetch(uEntityState, coord, 0).r & 7u;
    if (state == 1u || state == 2u) width = uHotWidth;
  }
  gl_Position = vec4(p.xy + corner * width * p.w / uViewport, p.zw);
  gl_Position.z -= (0.00001 + uWidth * uPickOffset) * p.w;
  vLocal = corner;
  vEntityId = uint(gl_InstanceID);
}
