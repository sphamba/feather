#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uDepth;
uniform sampler2D uNormal;
uniform mat4 uInvProj;
uniform float uRadius;
out float ao;

const int SAMPLES = 12;
const float TURNS = 5.0;
const float INTENSITY = 0.5;

ivec2 texel(vec2 uv) {
  ivec2 size = textureSize(uDepth, 0);
  return clamp(ivec2(uv * vec2(size)), ivec2(0), size - 1);
}

vec3 viewPos(ivec2 t) {
  vec2 uv = (vec2(t) + 0.5) / vec2(textureSize(uDepth, 0));
  vec4 p = uInvProj * vec4(vec3(uv, texelFetch(uDepth, t, 0).r) * 2.0 - 1.0, 1.0);
  return p.xyz / p.w;
}

void main() {
  ivec2 t = texel(vUv);
  if (texelFetch(uDepth, t, 0).r == 1.0) {
    ao = 1.0;
    return;
  }
  vec3 p = viewPos(t);
  vec3 n = texelFetch(uNormal, t, 0).xyz * 2.0 - 1.0;
  vec2 scale = 0.5 * uRadius / -p.z / vec2(uInvProj[0][0], uInvProj[1][1]);
  ivec2 c = ivec2(gl_FragCoord.xy);
  float phi = float((3 * c.x ^ c.y + c.x * c.y) * 10);
  float r2 = uRadius * uRadius;
  float sum = 0.0;
  for (int i = 0; i < SAMPLES; i++) {
    float a = (float(i) + 0.5) / float(SAMPLES);
    float angle = a * TURNS * 6.2831853 + phi;
    vec3 v = viewPos(texel(vUv + vec2(cos(angle), sin(angle)) * a * scale)) - p;
    float vv = dot(v, v);
    float f = max(1.0 - vv / r2, 0.0);
    sum += f * f * f * max((dot(v, n) - 0.01 * uRadius) / (vv + 0.01 * r2), 0.0);
  }
  ao = max(0.0, 1.0 - sum * uRadius * INTENSITY * 5.0 / float(SAMPLES));
}
