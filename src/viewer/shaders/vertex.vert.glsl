#version 300 es
layout(location = 0) in vec3 position;
uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uViewport;
uniform float uWidth;
uniform float uHotWidth;
uniform bool uSizeByState;
uniform highp usampler2D uEntityState;
uniform uint uStateOffset;
flat out vec3 vA;
flat out vec3 vB;
flat out float vRadius;
flat out uint vEntityId;

const vec2 CORNERS[6] = vec2[6](
  vec2(-1, -1), vec2(1, -1), vec2(1, 1),
  vec2(-1, -1), vec2(1, 1), vec2(-1, 1)
);

vec4 sphereNdcBounds(vec3 center, float radius) {
  float depth = -center.z;
  float depth2 = depth * depth - radius * radius;
  vec2 root = sqrt(max(center.xy * center.xy + vec2(depth2), vec2(0.0)));
  vec2 lo = (depth * center.xy - radius * root) / max(depth2, 1e-12);
  vec2 hi = (depth * center.xy + radius * root) / max(depth2, 1e-12);
  vec2 scale = vec2(uProj[0][0], uProj[1][1]);
  return vec4(lo * scale, hi * scale);
}

void main() {
  float width = uWidth;
  uint entityId = uint(gl_InstanceID);
  if (uSizeByState) {
    ivec2 size = textureSize(uEntityState, 0);
    uint index = uStateOffset + entityId;
    ivec2 coord = ivec2(int(index % uint(size.x)), int(index / uint(size.x)));
    uint state = texelFetch(uEntityState, coord, 0).r & 7u;
    if (state == 1u || state == 2u) width = uHotWidth;
  }
  vec3 center = (uView * vec4(position, 1.0)).xyz;
  float radius = width * -center.z / (uViewport.y * uProj[1][1]);
  vec4 bounds = sphereNdcBounds(center, radius);
  vec2 ndcCenter = 0.5 * (bounds.xy + bounds.zw);
  vec2 halfSize = 0.5 * (bounds.zw - bounds.xy) + 2.0 / uViewport;
  vec4 clip = uProj * vec4(center, 1.0);
  vec2 corner = CORNERS[gl_VertexID];
  gl_Position = vec4((ndcCenter + corner * halfSize) * clip.w, clip.zw);
  vA = center;
  vB = center;
  vRadius = radius;
  vEntityId = entityId;
}
