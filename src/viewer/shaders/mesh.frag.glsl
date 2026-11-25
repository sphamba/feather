#version 300 es
precision highp float;
in vec3 vNormal;
uniform vec3 uUp;
layout(location = 0) out vec4 color;
layout(location = 1) out vec4 normal;

const vec3 BASE = vec3(0.78, 0.8, 0.82);

void main() {
  vec3 n = normalize(gl_FrontFacing ? vNormal : -vNormal);
  float hemi = mix(0.55, 1.0, dot(n, uUp) * 0.5 + 0.5);
  float light = 0.45 * hemi + 0.55 * max(n.z, 0.0);
  color = vec4(BASE * light, 1.0);
  normal = vec4(n * 0.5 + 0.5, 1.0);
}
