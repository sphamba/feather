#version 300 es
precision highp float;
precision highp int;
in vec3 vNormal;
in vec3 vPosition;
in float vScalar;
flat in uint vEntityId;
uniform vec3 uUp;
uniform highp usampler2D uEntityState;
uniform sampler2D uColorMap;
uniform bool uResult;
uniform float uMax;
uniform int uBands;
uniform bool uPlate;
uniform float uPlateSize;
uniform sampler2D uLabel;
layout(location = 0) out vec4 color;
layout(location = 1) out vec4 normal;

const vec3 LIT = vec3(0.906, 0.922, 0.937);
const vec3 SHADED = vec3(0.663, 0.702, 0.745);

void main() {
  vec3 n = normalize(gl_FrontFacing ? vNormal : -vNormal);
  float light = clamp(0.4 + 0.6 * dot(n, uUp) + 0.35 * n.x, 0.0, 1.0);
  vec3 base = mix(SHADED, LIT, light);
  if (uPlate) {
    base *= vec3(0.114, 0.129, 0.149);
    vec2 uv = (vPosition.xy / uPlateSize + vec2(0.46)) / vec2(0.36, 0.08);
    if (all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0))))
      base = mix(base, vec3(1.0), texture(uLabel, uv).a);
  }
  if (uResult) {
    float value = clamp(vScalar / max(uMax, 1e-20), 0.0, 1.0);
    if (uBands > 0) {
      float bands = float(uBands);
      value = (min(floor(value * bands), bands - 1.0) + 0.5) / bands;
    }
    base = texture(uColorMap, vec2(value, 0.5)).rgb * mix(SHADED, LIT, light) / LIT;
  }
  ivec2 size = textureSize(uEntityState, 0);
  ivec2 coord = ivec2(int(vEntityId % uint(size.x)), int(vEntityId / uint(size.x)));
  uint state = uPlate ? 0u : texelFetch(uEntityState, coord, 0).r;
  vec3 tint = state == 2u ? vec3(0.95, 0.45, 0.12)
    : state == 3u ? vec3(0.118, 0.620, 0.416)
    : state == 4u ? vec3(0.890, 0.659, 0.106)
    : state == 5u ? vec3(0.55, 0.35, 0.85)
    : vec3(0.2, 0.65, 0.95);
  color = vec4(state == 0u ? base : mix(base, tint, 0.45), 1.0);
  normal = vec4(n * 0.5 + 0.5, 1.0);
}
