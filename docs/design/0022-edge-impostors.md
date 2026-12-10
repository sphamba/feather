# Edge and vertex impostors

Status: Done

## 1. Goal and limits

Draw feature edges as capsules and feature vertices as spheres. Use flat state colors, exact 3D depth and the current pixel sizes. Include the result marker and the pick pass. Keep all current views, positions, deformation, clipping, x-ray paths and colors.

Use the existing instanced 6-vertex quads as support geometry. Add no geometry buffers and no render passes.

| Item                    | Current                               | Required                                             |
| ----------------------- | ------------------------------------- | ---------------------------------------------------- |
| Edge shape              | Screen quad with a soft border        | Ray-capsule hit with analytic silhouette coverage    |
| Vertex and marker shape | Round screen quad                     | Ray-sphere hit with analytic silhouette coverage     |
| Depth                   | Constant NDC offset                   | Depth from the hit point or nearest silhouette point |
| Main surface depth      | Polygon offset                        | No offset against impostors                          |
| Pick                    | Wider shape, no caps and depth offset | Displayed shape, size and depth                      |
| Main anti-aliasing      | Alpha border                          | Existing MSAA target and premultiplied coverage      |
| Arrows                  | Share `edge.vert.glsl`                | Keep the current arrow shader in `arrow.vert.glsl`   |

The main pass already renders to a multisample framebuffer with at most 4 samples. No framebuffer change is needed. `Camera` currently has only a perspective projection, so no orthographic branch is needed.

Keep these physical pixel sizes, multiplied by `devicePixelRatio`.

| Object                   |                          Diameter |
| ------------------------ | --------------------------------: |
| Edge                     | 4 px, or 2 px on a stacked screen |
| Vertex                   |                             12 px |
| Hover or selected vertex |                             16 px |
| Result marker            |                              8 px |

For a view-space center at depth `d`, use `r = 0.5 * uWidth * 2 * d / (uViewport.y * uProj[1][1])`. Use the segment midpoint for a capsule. The nominal size then stays constant with zoom.

## 2. Support quads

Use the exact projected-sphere bounds on each axis and one physical pixel of padding. For center `(x, y, -d)` and radius `r`, calculate

```text
lo = scale * (d * axis - r * sqrt(axis² + d² - r²)) / (d² - r²)
hi = scale * (d * axis + r * sqrt(axis² + d² - r²)) / (d² - r²)
```

For a capsule, take the minimum and maximum bounds of both endpoint spheres. This box contains the projected capsule. The support plane goes through the segment midpoint. Its depth is only a raster support depth. The fragment shader supplies the final depth.

## 3. Shader changes

### 3.1 Shared fragment code

Add `src/viewer/shaders/impostor-common.glsl`. Prepend it to the edge, vertex and pick-impostor fragment sources. Those specific sources must not repeat `#version` or the precision statements.

`nearer()` returns the nearest nonnegative hit. With inputs at least zero, it returns their minimum.

```glsl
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
```

The signed distance is the ray-to-sphere or ray-to-segment distance minus the radius. `fwidth` converts it to pixel units. Coverage goes from 0 to 1 over about 1 px. Discard only when coverage is 0. On a miss inside that fringe, use the nearest radial point on the sphere or capsule. This point supplies depth for the border fragment.

### 3.2 Edge vertex shader

Replace `src/viewer/shaders/edge.vert.glsl` with this code.

```glsl
#version 300 es
layout(location = 0) in vec3 a;
layout(location = 1) in vec3 b;
layout(location = 2) in uint edgeId;
uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uViewport;
uniform float uWidth;
flat out vec3 vA;
flat out vec3 vB;
flat out float vRadius;
flat out uint vEntityId;

const vec2 CORNERS[6] = vec2[6](
  vec2(-1, -1), vec2(1, -1), vec2(1, 1),
  vec2(-1, -1), vec2(1, 1), vec2(-1, 1)
);

vec4 sphereNdcBounds(vec3 center, float radius) {
  float depth = -center.z;
  float depth2 = depth * depth - radius * radius;
  vec2 root = sqrt(max(center.xy * center.xy + vec2(depth2), vec2(0.0)));
  vec2 lo = (depth * center.xy - radius * root) / max(depth2, 1e-12);
  vec2 hi = (depth * center.xy + radius * root) / max(depth2, 1e-12);
  vec2 scale = vec2(uProj[0][0], uProj[1][1]);
  return vec4(lo * scale, hi * scale);
}

void main() {
  vec3 av = (uView * vec4(a, 1.0)).xyz;
  vec3 bv = (uView * vec4(b, 1.0)).xyz;
  vec3 middle = 0.5 * (av + bv);
  float radius = uWidth * -middle.z / (uViewport.y * uProj[1][1]);
  vec4 ba = sphereNdcBounds(av, radius);
  vec4 bb = sphereNdcBounds(bv, radius);
  vec2 lo = min(ba.xy, bb.xy);
  vec2 hi = max(ba.zw, bb.zw);
  vec2 center = 0.5 * (lo + hi);
  vec2 halfSize = 0.5 * (hi - lo) + 2.0 / uViewport;
  vec4 clip = uProj * vec4(middle, 1.0);
  vec2 corner = CORNERS[gl_VertexID];
  gl_Position = vec4((center + corner * halfSize) * clip.w, clip.zw);
  vA = av;
  vB = bv;
  vRadius = radius;
  vEntityId = edgeId;
}
```

### 3.3 Vertex and marker vertex shader

Replace `src/viewer/shaders/vertex.vert.glsl` with this code. Use the same `CORNERS` and `sphereNdcBounds` as in the edge shader.

```glsl
#version 300 es
layout(location = 0) in vec3 position;
uniform mat4 uView;
uniform mat4 uProj;
uniform vec2 uViewport;
uniform float uWidth;
uniform float uHotWidth;
uniform bool uSizeByState;
uniform highp usampler2D uEntityState;
uniform uint uStateOffset;
flat out vec3 vA;
flat out vec3 vB;
flat out float vRadius;
flat out uint vEntityId;

// CORNERS and sphereNdcBounds are identical to edge.vert.glsl.

void main() {
  float width = uWidth;
  uint entityId = uint(gl_InstanceID);
  if (uSizeByState) {
    ivec2 size = textureSize(uEntityState, 0);
    uint index = uStateOffset + entityId;
    ivec2 coord = ivec2(int(index % uint(size.x)), int(index / uint(size.x)));
    uint state = texelFetch(uEntityState, coord, 0).r & 7u;
    if (state == 1u || state == 2u) width = uHotWidth;
  }
  vec3 center = (uView * vec4(position, 1.0)).xyz;
  float radius = width * -center.z / (uViewport.y * uProj[1][1]);
  vec4 bounds = sphereNdcBounds(center, radius);
  vec2 ndcCenter = 0.5 * (bounds.xy + bounds.zw);
  vec2 halfSize = 0.5 * (bounds.zw - bounds.xy) + 2.0 / uViewport;
  vec4 clip = uProj * vec4(center, 1.0);
  vec2 corner = CORNERS[gl_VertexID];
  gl_Position = vec4((ndcCenter + corner * halfSize) * clip.w, clip.zw);
  vA = center;
  vB = center;
  vRadius = radius;
  vEntityId = entityId;
}
```

Remove `uPickOffset`, `uNoCaps`, `vLocal`, `vLength` and all NDC depth offsets from the impostor interfaces.

### 3.4 Visual fragment shaders

Keep the existing state lookup, x-ray filtering, tints and `EDGE` color. Change only shape evaluation, coverage and output color.

At the start of `edge.frag.glsl`, replace the screen-space border test with

```glsl
vec3 direction;
vec3 origin = viewRay(direction);
float t = capsuleHit(origin, direction, vA, vB, vRadius);
vec3 rayPoint;
vec3 segmentPoint;
float signedDistance = raySegmentDistance(origin, direction, vA, vB, rayPoint, segmentPoint) - vRadius;
float alpha = coverage(signedDistance);
if (alpha <= 0.0) discard;
vec3 surface = t >= 0.0
  ? origin + direction * t
  : segmentPoint + vRadius * normalize(rayPoint - segmentPoint);
writeHitDepth(surface);
```

At the start of `vertex.frag.glsl`, replace the round-quad test with

```glsl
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
```

In `edge.frag.glsl`, keep the existing tint assignment and replace its last color calculation with

```glsl
vec3 rgb = uXray || baseState != 0u ? tint : EDGE;
float opacity = (uXray ? 0.35 : 1.0) * alpha;
color = vec4(rgb * opacity, opacity);
```

In `vertex.frag.glsl`, keep the existing tint and base assignments and use

```glsl
vec3 rgb = uXray ? tint : base;
float opacity = (uXray ? 0.35 : 1.0) * alpha;
color = vec4(rgb * opacity, opacity);
```

Opaque and x-ray draws use premultiplied blending without alpha-to-coverage. Analytic coverage controls one blend and gives a continuous border ramp.

### 3.5 Pick fragment shader and arrows

Add `src/viewer/shaders/pick-impostor.frag.glsl`. Keep `pick.frag.glsl` for faces.

```glsl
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
```

Add `src/viewer/shaders/arrow.vert.glsl` with the current contents of `edge.vert.glsl`. Keep the arrow code unchanged.

## 4. Viewer changes

Program setup uses these imports and source composition.

```ts
import impostorCommon from './shaders/impostor-common.glsl?raw'
import pickImpostorFrag from './shaders/pick-impostor.frag.glsl?raw'
import arrowVert from './shaders/arrow.vert.glsl?raw'

const impostor = (fragment: string) => `${impostorCommon}\n${fragment}`
this.programs = {
  mesh: this.program(meshVert, meshFrag),
  pickFace: this.program(meshVert, pickFrag),
  pickEdge: this.program(edgeVert, impostor(pickImpostorFrag)),
  pickVertex: this.program(vertexVert, impostor(pickImpostorFrag)),
  line: this.program(lineVert, lineFrag),
  edge: this.program(edgeVert, impostor(edgeFrag)),
  vertex: this.program(vertexVert, impostor(vertexFrag)),
  arrow: this.program(arrowVert, arrowFrag),
  gtao: this.program(screenVert, gtaoFrag),
  blur: this.program(screenVert, blurFrag),
  composite: this.program(screenVert, compositeFrag),
}
```

Set the inverse projection with every edge or vertex matrix setup.

```ts
gl.uniformMatrix4fv(u.uInvProj!, false, invProj)
```

In `pick()`, use `const [proj, invProj] = this.camera.projection()`. Set `uCapsule` to 1 for edges and 0 for vertices. Remove the `uNoCaps` and `uPickOffset` writes. Use the display edge width. For pick vertices, set `uWidth = 12`, `uHotWidth = 16` and `uSizeByState = 1`, each multiplied by `devicePixelRatio` where applicable. Use `GL.LEQUAL` for pick edges and vertices so a later vertex can win an exact cap tie without bias.

Depth and blend state changes are

| Draw                      | Depth test          | Depth write | Blend             | Alpha-to-coverage |
| ------------------------- | ------------------- | ----------- | ----------------- | ----------------- |
| Opaque impostors          | On, `LEQUAL`        | On          | On, premultiplied | Off               |
| Hidden sliced marker      | Off                 | Off         | On, premultiplied | Off               |
| X-ray impostors           | Off                 | Off         | On, premultiplied | Off               |
| Pick                      | On, `LEQUAL`        | On          | Off               | Off               |
| Arrows and later overlays | Current x-ray rules | Off         | Current mode      | Off               |

Remove every polygon-offset call from `drawCap()` and remove `POLYGON_OFFSET_FILL` around the multisample mesh, cap and plate. Use `LEQUAL` for volume mesh lines while blended, then restore `LESS`.

Before opaque edges, execute

```ts
gl.enable(GL.BLEND)
gl.depthMask(true)
gl.blendFunc(GL.ONE, GL.ONE_MINUS_SRC_ALPHA)
gl.depthFunc(GL.LEQUAL)
```

Before the hidden marker, also disable the depth test and depth writes. Keep alpha-to-coverage off and premultiplied blending on. After the marker, restore depth testing, disable depth writes and keep the current blend mode for arrows. The x-ray block keeps depth testing and depth writes off and alpha-to-coverage off.

No other draw order changes.

## 5. Fallback options and cost

Do not implement these fallbacks unless the visual review requests them.

| Option       | Change                                                           | Limit                                           |
| ------------ | ---------------------------------------------------------------- | ----------------------------------------------- |
| Soft fringe  | Add a 1 px alpha fringe after the hard core, with no depth write | Extra blending and possible hidden-color mixing |
| Hard borders | Set alpha from `t >= 0` instead of analytic coverage             | Lowest shader cost, but staircase borders       |

Each pass keeps one instance per edge or vertex and one marker instance. Support area is about `(projectedLength + width + 2) * (width + 2)` pixels per edge and `(width + 2)²` pixels per sphere. X-ray passes repeat only existing instances. Picking is single sampled.

For 500 edges of mean projected length 30 px at 4 px width, support is about 108 000 pixels. Fifty 12 px vertices add about 9 800 pixels. Each fragment does one compact ray test, one distance test and `fwidth`. Analytic premultiplied coverage gives continuous border values on the existing MSAA target. `gl_FragDepth` can disable early depth rejection only for these small impostor passes. Opaque depth writes expose the exact surfaces to later draws. X-ray passes do not write depth.

## 6. Files and tests

| File                                                      | Change                                                         |
| --------------------------------------------------------- | -------------------------------------------------------------- |
| `src/viewer/shaders/impostor-common.glsl`                 | Add rays, intersections, distance coverage and depth           |
| `src/viewer/shaders/edge.vert.glsl`, `edge.frag.glsl`     | Add capsule impostor                                           |
| `src/viewer/shaders/vertex.vert.glsl`, `vertex.frag.glsl` | Add sphere impostor                                            |
| `src/viewer/shaders/pick-impostor.frag.glsl`              | Add matching pick shape and depth                              |
| `src/viewer/shaders/arrow.vert.glsl`                      | Preserve the current arrow path                                |
| `src/viewer/viewer.ts`                                    | Set programs, matrices, sizes, depth, blend and coverage state |
| `src/viewer/viewer.spec.ts`                               | Add source checks and extend draw-state and pick tests         |

Do not add a second TypeScript implementation of the ray math. Follow the existing shader-source test pattern.

Automated test list:

1. Check source composition, capsule and sphere calls, `fwidth` coverage, exact hit depth and removal of all old offsets.
2. Check that arrows use `arrowVert` and their shape is unchanged.
3. Capture `uInvProj`, the opaque depth-write and premultiplied blend state, disabled alpha-to-coverage and state restoration in the draw mock.
4. Check pick mode, display sizes, inverse projection and `LEQUAL`. Keep the cube vertex hover and click test.
5. Run the required commands.

```sh
pnpm -s vitest run --dir src
node_modules/.bin/vue-tsc --build
node_modules/.bin/oxlint src/viewer/viewer.ts src/viewer/viewer.spec.ts
node_modules/.bin/oxfmt --check docs/design/0022-edge-impostors.md src/viewer/viewer.ts src/viewer/viewer.spec.ts
```

Run `node_modules/.bin/oxfmt` on changed TypeScript and Markdown files before the format check if needed.

Browser check:

1. Start Vite without a blocking wait and record its PID. Check shader compilation.
2. On a flat face, verify that only the upper capsule half shows and foreground faces hide impostors.
3. Check zoom-independent sizes, complete round caps, smooth borders, crossing edges and vertex caps.
4. Check hover width, state colors, x-ray and visible or hidden result markers.
5. Click edge and vertex cores and silhouettes. Geometry in front must block a pick. Take a screenshot.
6. Stop Vite with the recorded PID.

## 7. Border halo and anti-aliasing

Alpha-to-coverage and fragment alpha must not both reduce an impostor border. Coverage first selects a part of the 4 samples. At those samples, the fragment alpha replaces the alpha 1.0 of an opaque face with a smaller value. The resolved pixel then has partial alpha above an opaque face. Browser composition adds the light page background to this pixel. Only 4 coverage levels are available, so the border can also show steps.

At device pixel ratio 1, a pixel on the upper border of the edge between two faces measured `(114, 123, 132, 215)` in the drawing buffer. The edge core measured `(76, 86, 96, 255)`, and the adjacent face measured `(229, 233, 237, 255)`. The displayed border pixel measured `(152, 161, 171, 255)` after composition with the page background.

Keep alpha-to-coverage off. Use the analytic coverage in one premultiplied alpha blend. In `edge.frag.glsl` and `vertex.frag.glsl`, use

```glsl
float opacity = (uXray ? 0.35 : 1.0) * alpha;
color = vec4(rgb * opacity, opacity);
```

Before opaque edges, use

```ts
gl.enable(GL.BLEND)
gl.depthMask(true)
gl.blendFunc(GL.ONE, GL.ONE_MINUS_SRC_ALPHA)
gl.depthFunc(GL.LEQUAL)
```

The measured border pixel now has `(108, 117, 126, 255)` in the drawing buffer. Its alpha is 255 above the opaque face. An adjacent lower border pixel has `(132, 141, 150, 255)`. The color changes over about 1 px, with 256 possible alpha levels instead of 4 sample-coverage levels.

## 8. Hidden bounding box size lines

The Part step draws its three size lines in the SVG overlay. This path has no part depth. Move only these lines to the existing capsule impostor program.

Plan:

1. Upload the six line endpoints in the usage frame to a small dynamic buffer. Draw three instanced capsule quads only in the Part step.
2. Keep depth writes off. Draw with `GREATER` depth and alpha 0.3, then with `LEQUAL` depth and alpha 1. Restore `LESS` depth. Use premultiplied alpha blending and the exact capsule depth. Use a flat color and a 3 CSS px width, multiplied by the device pixel ratio.
3. Keep the size text labels in the SVG overlay. Remove only the SVG line elements and their style. Do not change the normal edge impostors, vertex impostors or slice passes. Clear the flat color after the size lines.
4. Test the buffer data, the two pass states and the restored state. Compare before and after screenshots with a part in front of a size line. Compare the line widths and colors.

The Part step now shows dimension arrows in place of these size lines. Refer to [box dimensions](../architecture/viewer.md#box-dimensions).

The arrow fragment shader also has a soft border of about 1 device pixel with premultiplied color, from a signed distance to the arrow shape. Refer to [the viewer architecture](../architecture/viewer.md).
