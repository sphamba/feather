#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uAo;
uniform sampler2D uDepth;
uniform mat4 uInvProj;
uniform vec2 uDir;
uniform float uRadius;
out float ao;

float viewZ(vec2 uv) {
  vec4 p = uInvProj * vec4(0.0, 0.0, texture(uDepth, uv).r * 2.0 - 1.0, 1.0);
  return p.z / p.w;
}

void main() {
  vec2 step = uDir / vec2(textureSize(uAo, 0));
  float z = viewZ(vUv);
  float sum = 0.0;
  float total = 0.0;
  for (int i = -4; i <= 4; i++) {
    vec2 uv = vUv + float(i) * step;
    float w = exp(-float(i * i) / 8.0) * max(0.0, 1.0 - abs(viewZ(uv) - z) * 4.0 / uRadius);
    sum += texture(uAo, uv).r * w;
    total += w;
  }
  ao = sum / total;
}
