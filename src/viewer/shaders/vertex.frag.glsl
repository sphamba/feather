flat in uint vEntityId;
uniform highp usampler2D uEntityState;
uniform uint uStateOffset;
uniform bool uXray;
uniform bool uMarker;
uniform vec3 uMarkerColor;
layout(location = 0) out vec4 color;

void main() {
  vec3 direction;
  vec3 origin = viewRay(direction);
  float t = sphereHit(origin, direction, vA, vRadius);
  float rayT = max(-dot(origin - vA, direction), 0.0);
  vec3 rayPoint = origin + rayT * direction;
  float signedDistance = length(rayPoint - vA) - vRadius;
  float alpha = coverage(signedDistance);
  if (alpha <= 0.0) discard;
  vec3 surface = t >= 0.0
    ? origin + direction * t
    : vA + vRadius * normalize(rayPoint - vA);
  writeHitDepth(surface);
  ivec2 size = textureSize(uEntityState, 0);
  uint index = uStateOffset + vEntityId;
  ivec2 coord = ivec2(int(index % uint(size.x)), int(index / uint(size.x)));
  uint state = texelFetch(uEntityState, coord, 0).r;
  uint baseState = state & 7u;
  bool supportHighlight = (state & 40u) != 0u;
  bool loadHighlight = (state & 16u) != 0u;
  if (uXray && !uMarker && baseState != 1u && baseState != 2u && !supportHighlight && !loadHighlight)
    discard;
  vec3 tint = loadHighlight ? vec3(0.95, 0.45, 0.12)
    : supportHighlight ? ((state & 32u) != 0u ? vec3(0.890, 0.659, 0.106) : vec3(0.118, 0.620, 0.416))
    : baseState == 2u ? vec3(0.95, 0.45, 0.12)
    : baseState == 3u ? vec3(0.118, 0.620, 0.416)
    : baseState == 4u ? vec3(0.890, 0.659, 0.106)
    : vec3(0.2, 0.65, 0.95);
  vec3 base = baseState == 0u ? vec3(0.3, 0.34, 0.38) : tint;
  vec3 rgb = uMarker ? uMarkerColor : uXray ? tint : base;
  float opacity = (uXray && !uMarker ? 0.35 : 1.0) * alpha;
  color = vec4(rgb * opacity, opacity);
}
