#version 300 es
precision highp float;
precision highp int;
in vec2 vUv;
uniform highp sampler2D uDepth;
uniform sampler2D uNormal;
uniform mat4 uInvProj;
uniform float uRadius;
out float ao;

const int SLICES = 2;
const int STEPS = 6;
const float THICKNESS = 0.25;
const float BIAS = 0.1;
const float INTENSITY = 0.7;
const float PI = 3.14159265;
const int BAYER[16] = int[16](0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);

vec3 viewPos(ivec2 t, float depth) {
  vec2 uv = (vec2(t) + 0.5) / vec2(textureSize(uDepth, 0));
  vec4 p = uInvProj * vec4(vec3(uv, depth) * 2.0 - 1.0, 1.0);
  return p.xyz / p.w;
}

uint sectors(float a, float b) {
  uint lo = uint(round(clamp(min(a, b), 0.0, 1.0) * 32.0));
  uint hi = uint(round(clamp(max(a, b), 0.0, 1.0) * 32.0));
  return hi > lo ? 0xFFFFFFFFu >> (32u - (hi - lo)) << lo : 0u;
}

uint bits(uint x) {
  x -= x >> 1 & 0x55555555u;
  x = (x & 0x33333333u) + (x >> 2 & 0x33333333u);
  return (x + (x >> 4) & 0x0F0F0F0Fu) * 0x01010101u >> 24;
}

void main() {
  ivec2 size = textureSize(uDepth, 0);
  ivec2 t = min(ivec2(vUv * vec2(size)), size - 1);
  float depth = texelFetch(uDepth, t, 0).r;
  if (depth == 1.0) {
    ao = 1.0;
    return;
  }
  vec3 p = viewPos(t, depth);
  vec3 v = normalize(-p);
  vec3 n = normalize(texelFetch(uNormal, t, 0).xyz * 2.0 - 1.0);
  float pixels = 0.5 * uRadius / -p.z / uInvProj[1][1] * float(size.y);
  float thickness = THICKNESS * uRadius;
  vec2 c = floor(gl_FragCoord.xy);
  float rotation = fract(52.9829189 * fract(dot(c, vec2(0.06711056, 0.00583715))));
  float jitter = (float(BAYER[int(c.y) % 4 * 4 + int(c.x) % 4]) + 0.5) / 16.0;
  uint occluded = 0u;
  for (int s = 0; s < SLICES; s++) {
    float phi = (float(s) + rotation) * PI / float(SLICES);
    vec2 dir = vec2(cos(phi), sin(phi));
    vec3 axis = normalize(cross(vec3(dir, 0.0), v));
    vec3 pn = n - axis * dot(n, axis);
    float h = sign(dot(pn, cross(v, axis))) * acos(clamp(dot(pn, v) / max(length(pn), 1e-4), -1.0, 1.0));
    uint mask = 0u;
    for (int side = -1; side <= 1; side += 2) {
      for (int i = 0; i < STEPS; i++) {
        float x = (float(i) + jitter) / float(STEPS);
        ivec2 q = t + ivec2(round(float(side) * dir * (x * x * pixels + 2.0)));
        if (any(lessThan(q, ivec2(0))) || any(greaterThanEqual(q, size))) break;
        float d = texelFetch(uDepth, q, 0).r;
        if (d == 1.0) continue;
        vec3 delta = viewPos(q, d) - p;
        vec2 angles = acos(clamp(vec2(dot(normalize(delta), v), dot(normalize(delta - v * thickness), v)), -1.0, 1.0));
        angles = (float(side) * angles - h) / (PI - 2.0 * BIAS) + 0.5;
        mask |= sectors(angles.x, angles.y);
      }
    }
    occluded += bits(mask);
  }
  ao = max(0.0, 1.0 - 2.0 * INTENSITY * float(occluded) / float(32 * SLICES));
}
