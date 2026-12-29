#include <flutter/runtime_effect.glsl>
precision highp float;
uniform vec2 extent;
uniform float phase;
uniform vec3 a;
uniform vec3 b;
uniform vec3 c;
uniform vec3 d;
out vec4 fragColor;
void main(){
 vec2 uv=FlutterFragCoord().xy/extent;
 vec2 grid=uv;
 for(int i=1;i<=3;i++){
   float k=float(i);
   grid+=0.22/k*vec2(sin(phase*k+grid.y*4.3+k),cos(phase*0.86*k+grid.x*4.9));
 }
 grid=smoothstep(vec2(-0.15),vec2(1.15),grid);
 vec3 col=mix(mix(a,b,grid.x),mix(c,d,grid.x),grid.y);
 float lum=dot(col,vec3(.2126,.7152,.0722));
 fragColor=vec4(col*(.85-.43*lum)*(1.-.22*uv.y),1.);
}