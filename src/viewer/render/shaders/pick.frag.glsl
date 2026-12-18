#version 300 es
precision highp float;
precision highp int;
flat in uint vEntityId;
uniform uint uType;
out uint id;

void main() {
  id = (uType << 30) | (vEntityId + 1u);
}
