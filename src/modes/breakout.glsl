#version 100
precision highp float;
varying highp vec2 uv;
varying highp vec4 data;
varying lowp vec4 tint;
uniform vec3 Cool;
uniform vec3 Deep;
uniform vec3 Warm;
uniform vec4 Scene;

// BRDF

float hash(vec2 p) {
    return fract(52.982*fract(dot(p,vec2(0.06711,0.005838))));
}

// An etched rear plate with softly illuminated rails. In world units so
// grid intersections and the ball have the same scale at every resolution.
vec3 arena(vec2 p) {
    float time=Scene.x;
    float edge=min(p.x,16.0-p.x);
    float gate=min(edge,9.0-p.y);
    vec2 c=p-vec2(8.0,3.94);
    vec3 floorColor=Deep*0.18+vec3(0.017,0.008,0.038);
    float w=0.56+0.35*cos(c.x*0.72+time*0.19);
    float light=exp2(-abs(c.y+0.28*sin(c.x*0.83+0.2*time))*0.65);
    floorColor+=mix(Cool,Warm,0.16)*light*w*0.075;
    floorColor+=Warm*0.16*exp2(-length(c-vec2(5.9,1.6))*0.67);
    // Thin etched lines and luminous registration points.
    vec2 grid=abs(fract(p*1.25+0.5)-0.5);
    float fine=1.0-smoothstep(0.0,Scene.w*1.48,min(grid.x,grid.y));
    float point=1.0-smoothstep(0.011,0.031,length(grid));
    floorColor+=Cool*(fine*0.018+point*0.13)*(0.41+0.59*w);
    float rim=exp2(-gate*3.7)*(0.08+0.06*Scene.y);
    float paint=1.0-smoothstep(0.008,0.025,abs(gate-0.082));
    float key=step(0.57,fract(p.y*3.));
    floorColor+=Cool*(rim+paint*0.31+key*step(edge,0.145)*0.16);
    floorColor+=Warm*0.12*exp2(-abs(7.4-p.y)*1.5);
    return floorColor+(hash(gl_FragCoord.xy)-0.5)/255.;
}

void main() {
    if(data.x>2.5) {
        // A ruled luminous surface extruded down from the collision crest.
        float d=uv.y;
        float flash=Scene.z;
        vec3 light=mix(Cool,Warm,0.71*flash);
        float inner=exp2(-d*3.7);
        float rib=pow(0.5+0.5*cos(d*24.0-uv.x*1.15+Scene.x*1.32),9.);
        float lace=pow(0.5+0.5*cos(d*54.0-uv.x*0.45+Scene.x*1.06),4.);
        vec3 body=Deep*0.25+light*(0.065+0.44*inner);
        body+=light*(rib*0.34+lace*0.13)*exp2(-d*1.4);
        body+=light*0.47*exp2(-d*17.0);
        body+=vec3(0.5+flash*0.14)*exp2(-d*40.0);
        gl_FragColor=vec4(body,1.0);
        return;
    }
    if(data.x>1.5) {
        gl_FragColor=vec4(arena(uv),1.0);
        return;
    }
    bool ball=data.x>0.5;
    vec2 halfSize=data.yz;
    float minSize=min(halfSize.x,halfSize.y);
    float radius=ball ? minSize : 0.49*minSize;
    vec2 p=uv*halfSize;
    vec2 q=abs(p)-halfSize+radius;
    vec2 outside=max(q,0.);
    float sd=length(outside)+min(max(q.x,q.y),0.0)-radius;
    float aa=max(Scene.w*0.61,0.0001);
    if(sd>aa) discard;
    float coverage=1.0-smoothstep(-aa,aa,sd);
    float hot=data.w;
    vec3 n;
    if(ball) {
        n=normalize(vec3(uv,sqrt(max(0.,1.-dot(uv,uv)))));
    } else {
        // Rounded chamfer and slightly convex glass face.
        float b=1.0-smoothstep(0.0,radius*0.86,-sd);
        vec2 grad=sign(p)*outside/max(length(outside),0.0001);
        n=normalize(vec3(grad*b*1.95+uv*0.126,1.0));
    }
    vec3 base=linearize(tint.rgb);
    vec3 v=vec3(0.,0.,1.);
    float metal=ball ? 0.58 : 0.24;
    float rough=ball ? 0.21 : 0.28;
    vec3 key=vec3(1.0,0.84,0.73);
    vec3 col=indirect(n,v,base,metal,rough,Cool+0.23,key);
    col+=direct(n,v,normalize(vec3(-0.48,0.82,0.69)),base,metal,rough)*key*2.4;
    col+=direct(n,v,normalize(vec3(0.5,-0.48,0.32)),base,metal,rough)*Cool*2.1;
    col+=base*(0.07+0.46*hot);
    vec3 r=reflect(-v,n);
    float strip=exp2(-abs(r.y-0.64+0.21*r.x)*29.);
    col+=key*strip*(ball ? 1.15 : 0.38);
    if(!ball) {
        float trim=exp2(-abs(sd+radius*0.93)*149.);
        col+=base*trim*(0.15+hot*1.56);
        col+=base*hot*exp2(-abs(uv.y+0.33)*8.0)*1.27;
    }
    gl_FragColor=vec4(film(col),coverage*tint.a);
}
