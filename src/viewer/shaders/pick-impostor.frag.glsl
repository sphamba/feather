flat in uint vEntityId;
uniform uint uType;
uniform bool uCapsule;
out uint id;

void main() {
  vec3 direction;
  vec3 origin = viewRay(direction);
  float t;
  vec3 surface;
  if (uCapsule) {
    t = capsuleHit(origin, direction, vA, vB, vRadius);
    vec3 rayPoint;
    vec3 segmentPoint;
    float signedDistance = raySegmentDistance(origin, direction, vA, vB, rayPoint, segmentPoint) - vRadius;
    if (coverage(signedDistance) <= 0.0) discard;
    surface = t >= 0.0 ? origin + direction * t
      : segmentPoint + vRadius * normalize(rayPoint - segmentPoint);
  } else {
    t = sphereHit(origin, direction, vA, vRadius);
    float rayT = max(-dot(origin - vA, direction), 0.0);
    vec3 rayPoint = origin + rayT * direction;
    float signedDistance = length(rayPoint - vA) - vRadius;
    if (coverage(signedDistance) <= 0.0) discard;
    surface = t >= 0.0 ? origin + direction * t
      : vA + vRadius * normalize(rayPoint - vA);
  }
  writeHitDepth(surface);
  id = (uType << 30) | (vEntityId + 1u);
}
