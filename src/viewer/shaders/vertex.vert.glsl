#version 300 es
layout(location = 0) in vec3 position;
uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uViewport;
uniform float uWidth;
out vec2 vLocal;
flat out uint vEntityId;

const vec2 CORNERS[6] = vec2[6](
  vec2(-1, -1), vec2(1, -1), vec2(1, 1),
  vec2(-1, -1), vec2(1, 1), vec2(-1, 1)
);

void main() {
  vec4 p = uProj * uView * vec4(position, 1.0);
  vec2 corner = CORNERS[gl_VertexID];
  gl_Position = vec4(p.xy + corner * uWidth * p.w / uViewport, p.zw);
  gl_Position.z -= 0.00001 * p.w;
  vLocal = corner;
  vEntityId = uint(gl_InstanceID);
}
