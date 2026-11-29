#version 300 es
precision highp float;
precision highp int;

flat in vec3 vA;
flat in vec3 vB;
flat in float vRadius;
uniform mat4 uProj;
uniform mat4 uInvProj;
uniform vec2 uViewport;

vec3 viewRay(out vec3 direction) {
  vec2 ndc = 2.0 * gl_FragCoord.xy / uViewport - 1.0;
  vec4 point = uInvProj * vec4(ndc, 1.0, 1.0);
  direction = normalize(point.xyz / point.w);
  return vec3(0.0);
}

float nearer(float a, float b) {
  if (a < 0.0) return b;
  if (b < 0.0) return a;
  return min(a, b);
}

float sphereHit(vec3 origin, vec3 direction, vec3 center, float radius) {
  vec3 offset = origin - center;
  float b = dot(offset, direction);
  float discriminant = b * b - dot(offset, offset) + radius * radius;
  if (discriminant < 0.0) return -1.0;
  float root = sqrt(discriminant);
  return nearer(-b - root, -b + root);
}

float capsuleHit(vec3 origin, vec3 direction, vec3 a, vec3 b, float radius) {
  vec3 axis = b - a;
  float axisLength2 = dot(axis, axis);
  if (axisLength2 < 1e-12) return sphereHit(origin, direction, a, radius);
  vec3 offset = origin - a;
  float axisRay = dot(axis, direction);
  float axisOffset = dot(axis, offset);
  float rayOffset = dot(direction, offset);
  float aa = axisLength2 - axisRay * axisRay;
  float bb = axisLength2 * rayOffset - axisOffset * axisRay;
  float cc = axisLength2 * dot(offset, offset) - axisOffset * axisOffset
    - radius * radius * axisLength2;
  float hit = -1.0;
  if (abs(aa) > 1e-12) {
    float discriminant = bb * bb - aa * cc;
    if (discriminant >= 0.0) {
      float root = sqrt(discriminant);
      float t0 = (-bb - root) / aa;
      float t1 = (-bb + root) / aa;
      float y0 = axisOffset + t0 * axisRay;
      float y1 = axisOffset + t1 * axisRay;
      if (t0 >= 0.0 && y0 >= 0.0 && y0 <= axisLength2) hit = t0;
      if (t1 >= 0.0 && y1 >= 0.0 && y1 <= axisLength2) hit = nearer(hit, t1);
    }
  }
  hit = nearer(hit, sphereHit(origin, direction, a, radius));
  return nearer(hit, sphereHit(origin, direction, b, radius));
}

float raySegmentDistance(
  vec3 origin,
  vec3 direction,
  vec3 a,
  vec3 b,
  out vec3 rayPoint,
  out vec3 segmentPoint
) {
  vec3 axis = b - a;
  vec3 offset = origin - a;
  float bAxis = dot(direction, axis);
  float axis2 = dot(axis, axis);
  float dOffset = dot(direction, offset);
  float eOffset = dot(axis, offset);
  float denominator = axis2 - bAxis * bAxis;
  float rayT = denominator > 1e-12
    ? (bAxis * eOffset - axis2 * dOffset) / denominator
    : 0.0;
  float segmentT = clamp((bAxis * max(rayT, 0.0) + eOffset) / axis2, 0.0, 1.0);
  rayT = max(bAxis * segmentT - dOffset, 0.0);
  segmentT = clamp((bAxis * rayT + eOffset) / axis2, 0.0, 1.0);
  rayPoint = origin + rayT * direction;
  segmentPoint = a + segmentT * axis;
  return length(rayPoint - segmentPoint);
}

float coverage(float signedDistance) {
  float pixelWidth = max(fwidth(signedDistance), 1e-6);
  return clamp(0.5 - signedDistance / pixelWidth, 0.0, 1.0);
}

void writeHitDepth(vec3 point) {
  vec4 clip = uProj * vec4(point, 1.0);
  gl_FragDepth = 0.5 * clip.z / clip.w + 0.5;
}
