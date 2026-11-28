#version 300 es
layout(location = 0) in vec3 a;
layout(location = 1) in vec3 b;
layout(location = 2) in uint edgeId;
uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uViewport;
uniform float uWidth;
uniform bool uNoCaps;
out vec2 vLocal;
flat out float vLength;
flat out uint vEntityId;

const vec2 CORNERS[6] =
  vec2[6](vec2(0, -1), vec2(1, -1), vec2(1, 1), vec2(0, -1), vec2(1, 1), vec2(0, 1));

void main() {
  vec4 pa = uProj * uView * vec4(a, 1.0);
  vec4 pb = uProj * uView * vec4(b, 1.0);
  vec2 d = (pb.xy / pb.w - pa.xy / pa.w) * uViewport * 0.5;
  float len = length(d);
  d = len > 0.0 ? d / len : vec2(1.0, 0.0);
  vec2 corner = CORNERS[gl_VertexID];
  float along = corner.x * 2.0 - 1.0;
  vec4 p = corner.x > 0.0 ? pb : pa;
  vec2 offset = (vec2(-d.y, d.x) * corner.y + d * along * (uNoCaps ? 0.0 : 1.0)) * (0.5 * uWidth + 1.0) * (2.0 / uViewport);
  gl_Position = vec4(p.xy + offset * p.w, p.zw);
  gl_Position.z -= 0.00001 * p.w;
  vEntityId = edgeId;
  vLength = 2.0 * len / uWidth;
  float pad = (0.5 * uWidth + 1.0) / (0.5 * uWidth);
  vLocal = vec2(corner.x * vLength + along * pad, corner.y * pad);
}
