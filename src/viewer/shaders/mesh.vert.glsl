#version 300 es
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in uint faceId;
layout(location = 3) in vec3 displacement;
layout(location = 4) in float scalar;
layout(location = 5) in uint triangleId;
uniform mat4 uView;
uniform mat4 uProj;
uniform float uDeformation;
out vec3 vNormal;
out vec3 vPosition;
out vec3 vClipPosition;
out float vScalar;
flat out uint vEntityId;
flat out uint vTriangleId;

void main() {
  vNormal = mat3(uView) * normal;
  vPosition = position;
  vClipPosition = position + uDeformation * displacement;
  vScalar = scalar;
  vEntityId = faceId;
  vTriangleId = triangleId;
  gl_Position = uProj * uView * vec4(vClipPosition, 1.0);
}
