#version 300 es
precision highp float;
in vec3 vNormal;
uniform vec3 uUp;
layout(location = 0) out vec4 color;
layout(location = 1) out vec4 normal;

const vec3 LIT = vec3(0.906, 0.922, 0.937);
const vec3 SHADED = vec3(0.663, 0.702, 0.745);

void main() {
  vec3 n = normalize(gl_FrontFacing ? vNormal : -vNormal);
  float light = clamp(0.4 + 0.6 * dot(n, uUp) + 0.35 * n.x, 0.0, 1.0);
  color = vec4(mix(SHADED, LIT, light), 1.0);
  normal = vec4(n * 0.5 + 0.5, 1.0);
}
