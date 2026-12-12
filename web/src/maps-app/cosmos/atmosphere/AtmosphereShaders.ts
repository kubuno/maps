export const fullscreenVertex = `varying vec2 vUv; void main(){ vUv=uv; gl_Position=vec4(position.xy,0.0,1.0); }`

export const transmittanceFragment = `precision highp float;
uniform vec3 uBetaR,uBetaM,uBetaA; uniform float uTop,uBottom,uHR,uHM,uLayerWidth,uLayerHeight;
varying vec2 vUv;
float densityA(float h){ return max(0.0,1.0-abs(h-uLayerHeight)/max(uLayerWidth,1.0)); }
void main(){ float r=mix(uBottom,uTop,vUv.y); float mu=vUv.x*2.0-1.0;
 vec3 p=vec3(0.0,r,0.0), d=normalize(vec3(sqrt(max(0.0,1.0-mu*mu)),mu,0.0));
 float b=dot(p,d), c=dot(p,p)-uTop*uTop, h=max(0.0,b*b-c); float end=max(0.0,-b+sqrt(h));
 vec3 tau=vec3(0.0); const int N=40; float ds=end/float(N);
 for(int i=0;i<N;i++){ vec3 q=p+d*((float(i)+0.5)*ds); float alt=max(length(q)-uBottom,0.0); tau+=(uBetaR*exp(-alt/uHR)+uBetaM*exp(-alt/uHM)+uBetaA*densityA(alt))*ds; }
 gl_FragColor=vec4(exp(-min(tau,vec3(80.0))),1.0); }`

export const multipleScatteringFragment = `precision highp float;
uniform sampler2D uTrans; uniform vec3 uBetaR,uBetaM; uniform float uG,uHR,uHM;
varying vec2 vUv;
void main(){ vec3 sum=vec3(0.0); const int N=64;
 for(int i=0;i<N;i++){ float z=1.0-2.0*(float(i)+0.5)/float(N); float mu=2.0*fract(float(i)*0.61803398875)-1.0;
  vec3 t=texture2D(uTrans,vec2(mu*0.5+0.5,vUv.y)).rgb;
  float phaseR=0.0596831*(1.0+z*z); float d=max(1.0+uG*uG-2.0*uG*z,0.02); float phaseM=(1.0-uG*uG)/(12.56637*pow(d,1.5));
  sum+=t*(uBetaR*uHR*phaseR+uBetaM*uHM*phaseM); }
 float sunMu=vUv.x*2.0-1.0;
 vec3 sunT=texture2D(uTrans,vec2(sunMu*0.5+0.5,vUv.y)).rgb;
 gl_FragColor=vec4(sum*(12.56637/float(N))*sunT*0.08,1.0); }`

export const atmosphereFragment = `precision highp float;
uniform vec3 uCamPos,uSunPos,uBetaR,uBetaM,uBetaS,uBetaA,uGround; uniform sampler2D uTrans,uMulti;
uniform float uBottom,uTop,uHR,uHM,uLayerWidth,uLayerHeight,uG,uSunPower,uVenus,uMieScale,uTransitBoost;
varying vec3 vPos;
vec2 hit(vec3 o,vec3 d,float r){float b=dot(o,d),c=dot(o,o)-r*r,h=b*b-c;if(h<0.0)return vec2(1e20,-1e20);h=sqrt(h);return vec2(-b-h,-b+h);}
vec3 transToSpace(vec3 p,vec3 d){ float r=length(p),mu=dot(p/r,d); return texture2D(uTrans,vec2(mu*0.5+0.5,clamp((r-uBottom)/(uTop-uBottom),0.0,1.0))).rgb; }
float absDensity(float h){return max(0.0,1.0-abs(h-uLayerHeight)/max(uLayerWidth,1e-5));}
void main(){ vec3 rd=normalize(vPos-uCamPos); vec2 outer=hit(uCamPos,rd,uTop); float a=max(outer.x,0.0), b=outer.y; if(b<=a)discard;
 vec2 inner=hit(uCamPos,rd,uBottom); bool ground=inner.y>max(inner.x,0.0); if(ground)b=min(b,max(inner.x,0.0)); if(b<=a)discard;
 const int N=24; float ds=(b-a)/float(N); vec3 viewT=vec3(1.0), scatter=vec3(0.0), sun=normalize(uSunPos);
 float closestT=max(-dot(uCamPos,rd),0.0); float impact=length(uCamPos+rd*closestT); float farLightPath=0.0;
 for(int i=0;i<N;i++){ vec3 p=uCamPos+rd*(a+(float(i)+0.5)*ds); float h=max(length(p)-uBottom,0.0); float dr=exp(-h/uHR),dm=exp(-h/uHM),da=absDensity(h);
  vec3 ext=uBetaR*dr+uBetaM*dm+uBetaA*da; vec3 radial=normalize(p); float mu=dot(radial,sun); vec3 ts=transToSpace(p,sun); float shadow=1.0;
  float along=dot(p,sun); float perp=length(p-sun*along); if(along<0.0 && perp<uBottom)shadow=0.0;
  float ct=dot(rd,sun),pr=0.0596831*(1.0+ct*ct),den=max(1.0+uG*uG-2.0*uG*ct,0.02),pm=(1.0-uG*uG)/(12.56637*pow(den,1.5));
  // Forward Mie scattering produces a narrow aureole when the Sun is behind the body.
  float transitMie = uMieScale + uTransitBoost * pow(max(ct, 0.0), 10.0);
  vec3 source=(uBetaR*dr*pr+uBetaS*dm*pm*transitMie)*ts*shadow;
  // A small refractive-style limb term preserves the thin transit aureole that
  // pure scattering loses when the grazing view transmittance approaches zero.
  farLightPath += exp(-h/max(uHR*2.0,1e-5))*smoothstep(-0.02,0.08,mu)*shadow*ds/max(uHR,1e-5);
  vec3 ms=texture2D(uMulti,vec2(mu*0.5+0.5,clamp(h/(uTop-uBottom),0.0,1.0))).rgb;
  float sunLit=shadow*smoothstep(-0.02,0.08,mu);
  scatter+=viewT*(source+ms*(uBetaR*dr+uBetaS*dm*uMieScale)*sunLit)*uSunPower*ds;
  viewT*=exp(-ext*ds);
 }
 float transitPhase=pow(max(dot(rd,sun),0.0),12.0);
 float limbWidth=max(uHR*3.2,fwidth(impact)*1.35);
 float limbBand=exp(-pow((impact-uBottom)/max(limbWidth,1e-5),2.0));
 float aureoleStrength=transitPhase*limbBand*min(farLightPath,2.0)*uTransitBoost*uSunPower*2.5;
 float altitudeMix=smoothstep(0.0,uHR*2.0,impact-uBottom);
 vec3 aureole=mix(vec3(1.0,0.24,0.10),vec3(0.12,0.38,1.0),altitudeMix)*aureoleStrength;
 scatter+=aureole;
 float alpha=clamp(1.0-dot(viewT,vec3(0.333333)),0.0,0.995);
 if(uVenus>0.5 && ground){
  vec3 surface=uCamPos+rd*max(inner.x,0.0); vec3 surfaceNormal=normalize(surface); vec3 lightDir=normalize(uSunPos-surface);
  float mu=dot(surfaceNormal,lightDir); float wrap=0.12*smoothstep(-0.22,0.03,mu); float illumination=max(mu,0.0)+wrap;
  vec3 cloudDeck=uGround*(0.025+0.82*illumination); float deckAlpha=clamp(alpha,0.28,0.82);
  scatter=scatter*0.15+aureole*0.85+cloudDeck*deckAlpha; alpha=deckAlpha;
 }
 if(ground)alpha=min(alpha,0.78); if(alpha<0.001 && max(max(scatter.r,scatter.g),scatter.b)<0.001)discard;
 gl_FragColor=vec4(scatter/max(alpha,0.001),alpha); }`
