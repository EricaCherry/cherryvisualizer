#version 100
precision highp float;
varying highp vec2 uv;
uniform vec3 Warm;
uniform vec3 Cool;
uniform vec3 Horizon;
uniform vec4 SkyParams;
uniform vec2 Energy;

float hash(vec2 p) {
    vec3 v = fract(p.xyx * vec3(0.1031,0.1030,0.0973));
    v += dot(v,v.yzx+33.33);
    return fract((v.x+v.y)*v.z);
}
float noise(vec2 p) {
    vec2 i = floor(p), f = fract(p);
    f = f*f*(3.0-2.0*f);
    return mix(mix(hash(i),hash(i+vec2(1,0)),f.x),
               mix(hash(i+vec2(0,1)),hash(i+vec2(1,1)),f.x),f.y);
}
float mist(vec2 p) {
    return noise(p)*0.51+noise(p*2.05)*0.27+noise(p*4.13)*0.14+noise(p*8.2)*0.08;
}
float stars(vec2 p) {
    vec2 cell=floor(p);
    float h=hash(cell);
    vec2 d=fract(p)-0.15-0.7*vec2(hash(cell+49.5),hash(cell-12.4));
    float gain=0.64+0.36*sin(SkyParams.z*(0.6+h)+200.0*h);
    return step(0.89,h)*exp2(-dot(d,d)*42.0)*gain*(0.4+Energy.y);
}

void main() {
    float t=SkyParams.z;
    vec2 p=vec2((uv.x-0.5)*SkyParams.x+SkyParams.y,0.42-uv.y);
    float y=max(0.0,p.y);
    vec3 sky=vec3(0.015,0.018,0.064)+0.035*Cool;
    bool metro=SkyParams.w>0.5;
    float dust=stars(p*95.0)+0.65*stars(p*164.0);
    if (metro) {
        vec2 s=p-vec2(0.146,0.165);
        float r=length(s);
        float cloud=mist(vec2(p.x*4.0+t*0.013,p.y*23.0)+0.51*noise(p*7.0));
        sky+=vec3(0.15,0.078,0.25)*exp2(-y*2.0)+dust*0.33;
        sky=mix(sky,Horizon,exp2(-y*4.7));
        sky+=Warm*(0.42+0.1*Energy.x)*exp2(-r*7.4);
        sky+=mix(Warm,vec3(1.0,0.68,0.37),0.57)*exp2(-r*16.0)*0.66;
        vec3 sun=mix(vec3(1.0,0.54,0.38),vec3(1.0,0.98,0.87),smoothstep(-0.08,0.05,s.y));
        sky=mix(sky,sun,1.0-smoothstep(0.079,0.081,r));
        sky+=vec3(1.0,0.6,0.49)*0.3*exp2(-abs(r-0.08)*92.0);
        sky=mix(sky,0.54*Horizon+Warm*(0.08+0.25*exp2(-r*6.0)),smoothstep(0.53,0.85,cloud)*0.9);
        sky+=0.18*vec3(1.0,0.63,0.39)*smoothstep(0.47,0.60,cloud)*(1.0-smoothstep(0.58,0.69,cloud));
        // Two layers of towers, with fine lit floors only on the nearer skyline.
        for(int i=0;i<2;i++){
            float k=float(i);
            vec2 city=vec2((p.x+0.01*k+SkyParams.y*k)*mix(52.0,29.0,k),p.y*150.0);
            float h=hash(vec2(floor(city.x),k+37.0));
            float height=(0.015+h*h*0.066)*(1.0+abs(p.x))*(1.0-0.25*k);
            if (p.y<height && fract(city.x)<0.96) {
                vec3 b=Horizon*(0.72-0.34*k);
                vec2 glass=vec2(city.x*4.0,city.y);
                float lit=step(0.76,hash(floor(glass)))*step(fract(glass.y),0.30)*step(fract(glass.x),0.63);
                sky=b+Warm*lit*0.45*k;
            }
        }
    } else {
        vec2 q=p*4.0+vec2(t*0.01,0.0);
        float cloud=mist(q+mist(q*1.4)*1.5);
        sky+=mix(Cool,Warm,noise(q))*0.43*pow(cloud,2.6)+dust;
        // Ringed planet. Reconstruct a spherical normal for the terminator
        // and intersect an inclined annulus both behind and before the limb.
        vec2 s=p-vec2(-0.115,0.135);
        vec2 a=mat2(0.963,-0.27,0.27,0.963)*s/0.188;
        float r=length(a);
        vec3 n=vec3(a,sqrt(max(0.0,1.0-r*r)));
        float daylight=max(dot(n,normalize(vec3(0.8,0.62,-0.32))),0.0);
        float latitude=n.y+0.105*n.z;
        float band=mist(vec2(n.x*2.5+t*0.009,latitude*28.0));
        vec3 planet=mix(0.18*Cool,0.81*Cool+0.38*Warm,band)*daylight+vec3(0.04,0.05,0.13);
        planet+=Cool*(0.14+daylight)*pow(1.0-n.z,2.1);
        sky=mix(sky,planet,1.0-smoothstep(0.991,1.001,r));
        sky+=Cool*(0.23+daylight)*exp2(-abs(r-1.0)*18.0);
        float rr=length(a*vec2(1.0,5.0));
        float rings=smoothstep(1.13,1.28,rr)*(1.0-smoothstep(1.38,1.54,rr));
        rings+=0.45*step(1.58,rr)*step(rr,1.64)+0.36*step(1.66,rr)*step(rr,1.68);
        if(r>1.0 || a.y<0.0) {
            sky=mix(sky,0.62*Cool+0.29*Warm+0.26,rings*(0.3+0.52*noise(vec2(rr*116.0,15.0))));
        }
        float source=length(p-vec2(0.177,0.164));
        sky+=(Warm+0.22)*(exp2(-source*14.0)+exp2(-source*84.0)*2.1)*(0.86+0.18*Energy.x);
        sky+=Warm*exp2(-abs(p.y-0.164)*220.0)*exp2(-source*4.3);
    }
    sky=mix(sky,Horizon,1.0-smoothstep(-0.04,0.06,p.y));
    gl_FragColor=vec4(sky+(hash(gl_FragCoord.xy)-0.5)/255.0,1.0);
}
