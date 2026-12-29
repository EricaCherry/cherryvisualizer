#version 100
precision highp float;
varying vec2 uv;
uniform vec4 Frame, Audio, Params, Ink, Cool, Hot, Pearl;
#define t Frame.x
#define cool Cool.rgb
#define hot Hot.rgb
#define white Pearl.rgb
#define ink Ink.rgb
#define bass Audio.x
#define mid Audio.y
#define high Audio.z

float hash(vec2 p) {
    vec3 x=fract(p.xyx*vec3(.1031,.1030,.0973));
    x+=dot(x,x.yzx+33.33);
    return fract((x.x+x.y)*x.z);
}
float noise2(vec2 p) {
    vec2 i=floor(p), f=fract(p);
    f=f*f*(3.-2.*f);
    return mix(mix(hash(i),hash(i+vec2(1.,0.)),f.x),
               mix(hash(i+vec2(0.,1.)),hash(i+1.),f.x),f.y);
}
mat2 rot(float a) {
    float c=cos(a),s=sin(a);
    return mat2(c,s,-s,c);
}
float cloud(vec2 p){
    float n=0.,a=.52;
    for(int i=0;i<6;i++){
        n+=a*noise2(p);
        p=mat2(1.65,1.25,-1.25,1.65)*p+9.2;
        a*=.49;
    }
    return n;
}
float stars(vec2 p,float scale){
    vec2 q=p*scale, i=floor(q);
    float r=hash(i+14.);
    vec2 d=fract(q)-.15-.7*vec2(hash(i),hash(i+25.));
    float rr=length(d)*Frame.w/scale;
    float flicker=.80+.2*sin(r*130.+t*(1.+high*3.));
    float dotLight=exp(-rr*rr/(.2+1.05*r))*flicker;
    float flare=exp(-rr*.45)*exp(-min(abs(d.x),abs(d.y))*Frame.w/scale*2.);
    return step(.72,r)*r*r*(dotLight+step(.983,r)*flare);
}

vec3 galaxy(vec2 p,vec3 sky){
    vec2 q=rot(-.28)*p;
    q.y*=1.86;
    float r=length(q)/(.9+bass*.09+Params.w*.06);
    vec2 z=rot(-Params.x)*q;
    float a=atan(z.y,z.x+.00001);
    vec2 arms=rot(-6.4*r)*z;
    float n=cloud(arms*6.5+14.);
    float fine=cloud(arms*50.+3.);
    float dust=cloud(arms*17.+vec2(.04*t,1.));
    float pat=cos(Params.y*(a-6.4*r)+5.*(n-.5)+1.4*(fine-.5));
    float spiral=pow(.501+.499*pat,1.7);
    float body=(1.-smoothstep(.22,.89,r))*(.22+.84*spiral);
    float hotCore=exp(-7.2*r);
    float gas=body*(n*.35+1.25*dust*dust+fine*.42);
    vec3 light=mix(cool,hot,clamp(1.15-r*1.65+.52*(n-.5),0.,1.));
    vec3 c=sky+light*gas*.94+vec3(.18,.06,.32)*gas;
    c+=mix(white,cool,.28)*gas*pow(fine,5.)*3.;
    c*=1.-.62*smoothstep(.42,.72,dust)*smoothstep(.13,.65,spiral)*body;
    float specks=stars(z,220.)+.85*stars(z,87.)+.5*stars(z,140.);
    c+=white*specks*body*(.5+fine*3.)*Params.z;
    c+=hotCore*(hot*1.7+white*.43)+white*exp(-20.*r)*(1.6+Params.w);
    c+=mix(hot,white,.5)*exp(-abs(p.y)*210.-abs(p.x)*7.)*(.5+bass*.3);
    return c;
}

vec3 nebula(vec2 p,vec3 sky) {
    vec2 q=rot(.45)*p;
    q.x+=.03*sin(t*.21);
    vec2 curl=vec2(cloud(3.*q+t*.016),cloud(q*3.7-t*.023));
    float n=cloud(3.8*q+curl*2.7),f=cloud(18.*q+curl*4.);
    float d=abs(q.y+.13*sin(q.x*6.)+.45*(n-.5));
    float plume=exp(-5.*d)*pow(n+.45*f,3.);
    vec3 c=sky+mix(hot,cool,smoothstep(-.37,.4,q.x+n-.5))*plume*(.95+.6*mid);
    c+=white*pow(plume,3.)*.24;
    c+=hot*exp(-length(p)*7.)*(.4+Params.x*.26);
    return c;
}

vec3 storm(vec2 p,vec3 sky){
    float moon=length(p-vec2(-.34,.22));
    vec3 c=sky+mix(cool,white,.5)*(.44*exp(-moon*6.)+1.-smoothstep(.065,.068,moon));
    for(int i=0;i<4;i++){
        float k=float(i);
        vec2 q=p*vec2(2.2,4.)*(1.+k*.37)+vec2(Params.x*(1.+k)*3.,k*18.);
        float n=cloud(q+cloud(q*.9)*.46);
        float edge=p.y+.118*k-.45*(n-.47)-.18*Params.y;
        vec3 fog=mix(cool,hot,.16+.22*k)*(.35+.47*n)*exp(-abs(edge)*11.);
        float bolt=exp(-abs(uv.x-Params.w)*12.);
        fog+=white*bolt*Params.z*(.11+.55*n);
        fog*=.9+.23*bass;
        c=mix(c,ink+fog+cool*.12*n,1.-smoothstep(-.055,.056,edge));
    }
    return c;
}

vec3 lava(vec2 p) {
    // Analytic gradient of the inverse square field gives a curved normal
    // even as droplets merge and split. The fresnel edge reflects cool light.
    float v=0.;vec2 g=vec2(0.);
    for(int i=0;i<12;i++) {
        if(float(i)>=Params.x) break;
        float k=float(i);
        vec2 b=vec2(.59*sin(7.93*k+.29*t*Params.z),.33*cos(4.46*k+t*(.22+.04*k)));
        vec2 d=p-b;
        float r=(.065+.022*sin(5.*k+1.3))*(1.+bass*.32+Params.w*.2);
        float f=1./(.0007+dot(d,d));
        v+=r*r*f;
        g+=2.*d*r*r*f*f;
    }
    float z=sqrt(max(0.,v-1.));
    vec3 N=normalize(vec3(g*.067,1.9*z+.035));
    float rim=pow(1.-N.z,2.);
    float gloss=pow(max(0.,dot(N,normalize(vec3(-.4,.55,.72)))),58.);
    vec3 glow=hot*(.4+.3*Params.y+.22*mid);
    vec3 shell=mix(glow,white,.28*max(N.y,0.))+cool*rim*.87+white*gloss*.96;
    shell+=hot*.22*exp(-z*4.)+cool*.1*exp(-v*.6);
    vec3 bg=ink+glow*.28*min(1.,v*v)+cool*.06*(p.y+.5);
    return mix(bg,shell,smoothstep(.98,1.02,v));
}

void main(){
    vec2 p=(uv-.5)*vec2(Frame.z,-1.);
    float id=Frame.y;
    vec3 sky=ink+mix(cool,hot,.53)*.055*(1.-length(p));
    if(id<5. || id==6.) sky+=white*(.7*stars(p,37.)+.48*stars(p,78.));
    vec3 c=sky;
    if(id<.5) c=galaxy(p,sky);
    else if(id<1.5) c=nebula(p,sky);
    else if(id<2.5) c=storm(p,sky);
    else if(id<3.5){
        vec2 q=vec2(p.x/(1.55-p.y),.023*t);
        float rays=pow(cloud(q*vec2(13.,1.)),3.);
        c=ink+cool*exp((p.y-.5)*3.)*(.29+1.65*rays+.13*mid)+sky*.45;
    }else if(id<4.5){
        float sun=length(p-vec2(.19,.177));
        float horizon=exp(-7.*abs(p.y-.095));
        float bands=step(.32,fract(p.y*64.))*.36+.64;
        c+=hot*(horizon*.85+exp(-sun*5.)*.45)+cool*.16*cloud(p*6.+.01*t);
        c+=mix(hot,white,.63)*(1.-smoothstep(.109,.111,sun))*bands;
    }else if(id<5.5){
        float r=length(p);
        float d=r-Params.x;
        vec2 q=normalize(p+vec2(.0001))*3.1;
        float f=cloud(q+vec2(t*.4,-d*13.+t));
        float a=exp(-abs(d)*(18.-f*14.))*smoothstep(.2,.9,f);
        c+=(hot*1.45+cool*.12)*a*(.75+Params.y)+white*exp(-abs(d)*160.);
        c=mix(ink,c,smoothstep(-.018,0.,d));
    }else if(id<6.5) {
        c+=mix(hot,cool,.57)*cloud(p*4.+t*.02)*.32;
        c+=cool*exp(-length(p)*7.)*(.5+mid*.3);
    }else if(id<7.5){
        c+=mix(cool,hot,smoothstep(-.4,.5,p.x))*exp(-dot(p,p)*6.)*.32;
        c+=cool*exp(-abs(p.y+.32)*9.)*.065;
    }else c=lava(p);
    gl_FragColor=vec4(c,1.);
}
