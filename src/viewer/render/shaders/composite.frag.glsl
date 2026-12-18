#version 300 es
precision highp float;
in vec2 vUv;
uniform sampler2D uColor;
uniform sampler2D uAo;
out vec4 color;

void main() {
  vec4 c = texelFetch(uColor, ivec2(gl_FragCoord.xy), 0);
  color = vec4(c.rgb * texture(uAo, vUv).r, c.a);
}
