#version 300 es
precision highp float;
precision highp int;
flat in uint vFaceId;
out uint id;

void main() {
  id = vFaceId + 1u;
}
