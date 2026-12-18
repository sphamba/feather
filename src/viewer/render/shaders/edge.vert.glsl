#version 300 es
layout(location = 0) in vec3 a;
layout(location = 1) in vec3 b;
layout(location = 2) in uint edgeId;
uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uViewport;
uniform float uWidth;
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
  vec3 av = (uView * vec4(a, 1.0)).xyz;
  vec3 bv = (uView * vec4(b, 1.0)).xyz;
  vec3 middle = 0.5 * (av + bv);
  float radius = uWidth * -middle.z / (uViewport.y * uProj[1][1]);
  vec4 ba = sphereNdcBounds(av, radius);
  vec4 bb = sphereNdcBounds(bv, radius);
  vec2 lo = min(ba.xy, bb.xy);
  vec2 hi = max(ba.zw, bb.zw);
  vec2 center = 0.5 * (lo + hi);
  vec2 halfSize = 0.5 * (hi - lo) + 2.0 / uViewport;
  vec4 clip = uProj * vec4(middle, 1.0);
  vec2 corner = CORNERS[gl_VertexID];
  gl_Position = vec4((center + corner * halfSize) * clip.w, clip.zw);
  vA = av;
  vB = bv;
  vRadius = radius;
  vEntityId = edgeId;
}
