#version 300 es
layout(location = 0) in vec3 position;
layout(location = 1) in vec3 normal;
layout(location = 2) in uint faceId;
uniform mat4 uView;
uniform mat4 uProj;
out vec3 vNormal;
flat out uint vEntityId;

void main() {
  vNormal = mat3(uView) * normal;
  vEntityId = faceId;
  gl_Position = uProj * uView * vec4(position, 1.0);
}
