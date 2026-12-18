#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uAo;
uniform highp sampler2D uDepth;
uniform sampler2D uNormal;
uniform mat4 uInvProj;
uniform vec2 uDir;
uniform float uRadius;
out float ao;

vec3 viewPos(vec2 uv) {
  vec4 p = uInvProj * vec4(vec3(uv, texture(uDepth, uv).r) * 2.0 - 1.0, 1.0);
  return p.xyz / p.w;
}

void main() {
  vec2 step = uDir / vec2(textureSize(uAo, 0));
  vec3 p = viewPos(vUv);
  vec3 n = texture(uNormal, vUv).xyz * 2.0 - 1.0;
  float sum = 0.0;
  float total = 0.0;
  for (int i = -4; i <= 4; i++) {
    vec2 uv = vUv + float(i) * step;
    float w = exp(-float(i * i) / 8.0) * max(0.0, 1.0 - abs(dot(viewPos(uv) - p, n)) * 4.0 / uRadius);
    sum += texture(uAo, uv).r * w;
    total += w;
  }
  ao = sum / total;
}
