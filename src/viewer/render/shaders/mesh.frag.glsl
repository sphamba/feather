#version 300 es
precision highp float;
precision highp int;
in vec3 vNormal;
in vec3 vPosition;
in vec3 vClipPosition;
in float vScalar;
flat in uint vEntityId;
flat in uint vTriangleId;
uniform mat4 uView;
uniform vec3 uUp;
uniform bool uLayers;
uniform vec3 uLayerDirection;
uniform float uLayerPitch;
uniform float uLayerOrigin;
uniform highp usampler2D uEntityState;
uniform sampler2D uColorMap;
uniform bool uResult;
uniform float uMax;
uniform int uBands;
uniform bool uPlate;
uniform float uPlateSize;
uniform sampler2D uLabel;
uniform bool uXray;
uniform bool uGhost;
uniform vec4 uClip;
uniform bool uClipOn;
uniform bool uCap;
uniform int uElements;
uniform vec3 uElementColors[4];
uniform highp usampler2D uLoadMask;
uniform highp sampler2D uLoadSegments;
uniform bool uLoadRegionOn;
uniform int uLoadSegmentCount;
layout(location = 0) out vec4 color;
layout(location = 1) out vec4 normal;

const vec3 LIT = vec3(0.906, 0.922, 0.937);
const vec3 SHADED = vec3(0.663, 0.702, 0.745);

float segmentDistanceSquared(vec3 point, vec3 a, vec3 b) {
  vec3 direction = b - a;
  float lengthSquared = dot(direction, direction);
  float fraction = lengthSquared == 0.0 ? 0.0
    : clamp(dot(point - a, direction) / lengthSquared, 0.0, 1.0);
  vec3 offset = point - a - fraction * direction;
  return dot(offset, offset);
}

vec3 layerNormal(vec3 n) {
  float s = (dot(vPosition, uLayerDirection) - uLayerOrigin) / uLayerPitch;
  float f = fract(s) - 0.5;
  float nd = dot(n, uLayerDirection);
  float fade = max(smoothstep(0.85, 0.95, abs(nd)), smoothstep(0.3, 0.5, fwidth(s)));
  vec3 tangent = uLayerDirection - nd * n;
  float tangentLength = length(tangent);
  if (fade >= 1.0 || tangentLength < 1e-8) return n;
  float angle = 2.0 * f * radians(20.0);
  vec3 tilted = cos(angle) * n + sin(angle) * tangent / tangentLength;
  return normalize(mix(tilted, n, fade));
}

uint loadRegionKinds() {
  ivec2 size = textureSize(uLoadMask, 0);
  ivec2 coord = ivec2(int(vTriangleId) % size.x, int(vTriangleId) / size.x);
  uint mask = texelFetch(uLoadMask, coord, 0).r;
  if (uXray) mask &= 1u;
  uint kinds = 0u;
  if (mask == 0u) return kinds;
  ivec2 segmentSize = textureSize(uLoadSegments, 0);
  for (int i = 0; i < uLoadSegmentCount; i++) {
    ivec2 aCoord = ivec2((2 * i) % segmentSize.x, (2 * i) / segmentSize.x);
    ivec2 bCoord = ivec2((2 * i + 1) % segmentSize.x, (2 * i + 1) / segmentSize.x);
    vec4 b = texelFetch(uLoadSegments, bCoord, 0);
    uint kind = uint(b.w);
    if ((mask & kind & ~kinds) == 0u) continue;
    vec4 a = texelFetch(uLoadSegments, aCoord, 0);
    if (segmentDistanceSquared(vPosition, a.xyz, b.xyz) <= a.w * a.w) kinds |= kind;
  }
  return kinds;
}

void main() {
  if (uClipOn && dot(vClipPosition, uClip.xyz) + uClip.w > 0.0) discard;
  vec3 n = normalize(gl_FrontFacing ? vNormal : -vNormal);
  vec3 litNormal = n;
  if (uLayers && !uPlate && !uCap && !uXray) {
    vec3 partNormal = normalize(transpose(mat3(uView)) * n);
    litNormal = normalize(mat3(uView) * layerNormal(partNormal));
  }
  float light = clamp(0.4 + 0.6 * dot(litNormal, uUp) + 0.35 * litNormal.x, 0.0, 1.0);
  vec3 base = mix(SHADED, LIT, light);
  if (uPlate) {
    base *= vec3(0.114, 0.129, 0.149);
    vec2 uv = (vPosition.xy / uPlateSize + vec2(0.46)) / vec2(0.36, 0.08);
    if (vPosition.z > -1e-3 * uPlateSize && all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0))))
      base = mix(base, vec3(1.0), texture(uLabel, uv).a);
  }
  if (uResult) {
    float value = clamp(vScalar / max(uMax, 1e-20), 0.0, 1.0);
    if (uBands > 0) {
      float bands = float(uBands);
      value = (min(floor(value * bands), bands - 1.0) + 0.5) / bands;
    }
    vec3 mapped = uElements == 0 || (uElements == 2 && vScalar >= 0.0)
      ? texture(uColorMap, vec2(value, 0.5)).rgb
      : uElementColors[vScalar < 0.0 ? 3 : int(vScalar + 0.5)];
    base = mapped * mix(SHADED, LIT, light) / LIT;
  }
  ivec2 size = textureSize(uEntityState, 0);
  ivec2 coord = ivec2(int(vEntityId % uint(size.x)), int(vEntityId / uint(size.x)));
  uint state = uPlate || uCap ? 0u : texelFetch(uEntityState, coord, 0).r;
  uint baseState = state & 7u;
  bool supportHighlight = (state & 40u) != 0u;
  uint zone = uLoadRegionOn && !uPlate && !uCap ? loadRegionKinds() : 0u;
  bool loadHighlight = (state & 16u) != 0u || (zone & 1u) != 0u;
  if (uXray && baseState != 1u && baseState != 2u && !supportHighlight && !loadHighlight)
    discard;
  vec3 tint = loadHighlight ? vec3(0.95, 0.45, 0.12)
    : supportHighlight ? ((state & 32u) != 0u ? vec3(0.890, 0.659, 0.106) : vec3(0.118, 0.620, 0.416))
    : baseState == 2u ? vec3(0.95, 0.45, 0.12)
    : baseState == 3u ? vec3(0.118, 0.620, 0.416)
    : baseState == 4u ? vec3(0.890, 0.659, 0.106)
    : baseState == 6u ? vec3(0.600, 0.380, 0.040)
    : baseState == 1u ? vec3(0.2, 0.65, 0.95)
    : (zone & 2u) != 0u ? vec3(0.118, 0.620, 0.416)
    : (zone & 4u) != 0u ? vec3(0.890, 0.659, 0.106)
    : (zone & 16u) != 0u ? vec3(0.553, 0.247, 0.820)
    : vec3(0.95, 0.45, 0.12);
  vec3 shaded = baseState == 0u && zone == 0u ? base : mix(base, tint, 0.45);
  float opacity = uXray ? 0.35 : uGhost ? 0.3 : 1.0;
  color = vec4((uXray ? tint : shaded) * opacity, opacity);
  normal = vec4(n * 0.5 + 0.5, 1.0);
}
