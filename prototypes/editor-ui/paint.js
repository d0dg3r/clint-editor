// PROTOTYPE: drawn stand-ins for real footage, plus the preview "engine".
const TAU=Math.PI*2, mk=(w,h)=>Object.assign(document.createElement('canvas'),{width:w,height:h});
function grad(g,h,...c){ const a=g.createLinearGradient(0,0,0,h); c.forEach((x,i)=>a.addColorStop(i/(c.length-1),x)); return a; }
const disc=(g,x,y,r,c)=>{ g.fillStyle=c; g.beginPath(); g.arc(x,y,Math.max(0,r),0,TAU); g.fill(); };
function ridge(g,w,h,base,amp,f,off,c){ g.fillStyle=c; g.beginPath(); g.moveTo(0,h); for(let i=0;i<=80;i++){ const x=i/80; g.lineTo(x*w,h*(base-amp*(Math.abs(Math.sin(x*f+off))*.7+Math.sin(x*f*2.7+off*1.6)*.25))); } g.lineTo(w,h); g.fill(); }
const SC={
  beach(g,t,w,h){ g.fillStyle=grad(g,h*.6,'#4d8fc4','#f3c99a'); g.fillRect(0,0,w,h); disc(g,w*.72,h*(.3+t*.008),h*.08,'#fff0c2'); g.fillStyle=grad(g,h,'#2d7fa0','#1d6280'); g.fillRect(0,h*.52,w,h);
    g.strokeStyle='#ffffff55'; g.lineWidth=h*.006; for(let r=0;r<5;r++){ g.beginPath(); for(let i=0;i<=40;i++) g.lineTo(i/40*w,h*(.56+r*.05)+Math.sin(i*.8+t*2+r*2)*h*.006); g.stroke(); }
    const x=w*(.15+t*.03),y=h*.52; g.fillStyle='#fff'; g.beginPath(); g.moveTo(x,y-h*.17); g.lineTo(x+h*.09,y-h*.02); g.lineTo(x,y-h*.02); g.fill(); g.fillStyle='#8d3b2f'; g.fillRect(x-h*.05,y-h*.015,h*.15,h*.025); ridge(g,w,h,.86,.05,2,1,'#dfb980'); },
  mountain(g,t,w,h){ g.fillStyle=grad(g,h,'#88b7d9','#e9eef0'); g.fillRect(0,0,w,h); const o=t*.05; ridge(g,w,h,.62,.4,5,o,'#8ba3b8'); ridge(g,w,h,.75,.3,6,o*2+1,'#5d7d86'); ridge(g,w,h,.92,.22,4,o*3+2,'#35593f');
    g.strokeStyle='#334'; g.lineWidth=h*.007; for(let i=0;i<4;i++){ const x=w*((.1+i*.07+t*.05)%1.1),y=h*(.2+i%2*.05),f=Math.sin(t*8+i)*h*.015; g.beginPath(); g.moveTo(x-h*.03,y-f); g.lineTo(x,y); g.lineTo(x+h*.03,y-f); g.stroke(); } },
  forest(g,t,w,h){ g.fillStyle=grad(g,h,'#cfdc9a','#4e7a45'); g.fillRect(0,0,w,h); disc(g,w*.6,h*.2,h*.3,'#fffbd055'); for(let l=0;l<3;l++) for(let i=0;i<9;i++){ g.fillStyle=['#7d9a5c','#4d6b3c','#283d25'][l]; const x=w*((i*.13+l*.05+Math.sin(i*7+l)*.03)%1.1); g.fillRect(x,0,w*(.012+l*.012),h*(.7+l*.12)); } ridge(g,w,h,.88,.06,7,3,'#22351f'); },
  cat(g,t,w,h){ g.fillStyle=grad(g,h,'#e6cdb5','#b98f73'); g.fillRect(0,0,w,h); const s=Math.min(w,h),x=w*.5+Math.sin(t*1.5)*s*.05,y=h*.5+Math.abs(Math.sin(t*3))*-s*.03,o='#5b4a44'; g.fillStyle=o; g.beginPath(); g.ellipse(x,y+s*.42,s*.27,s*.33,0,0,TAU); g.fill();
    for(const d of[-1,1]){ g.beginPath(); g.moveTo(x+d*s*.24,y-s*.32); g.lineTo(x+d*s*.23,y); g.lineTo(x+d*s*.04,y-s*.17); g.fill(); } disc(g,x,y,s*.24,o); const b=t%3<.15?.1:1; for(const d of[-1,1]){ g.fillStyle='#d9e27a'; g.beginPath(); g.ellipse(x+d*s*.095,y-s*.02,s*.05,s*.05*b,0,0,TAU); g.fill(); g.fillStyle='#111'; g.beginPath(); g.ellipse(x+d*s*.095,y-s*.02,s*.016,s*.043*b,0,0,TAU); g.fill(); } disc(g,x,y+s*.07,s*.02,'#e2a0a0'); },
  fire(g,t,w,h){ g.fillStyle=grad(g,h,'#0c1430','#2a1c26'); g.fillRect(0,0,w,h); for(let i=0;i<40;i++) disc(g,w*((i*.37)%1),h*((i*.23)%.55),h*.003,'#fff'); const r=g.createRadialGradient(w/2,h*.75,0,w/2,h*.75,h*.6); r.addColorStop(0,'#ff8a2b99'); r.addColorStop(1,'#ff8a2b00'); g.fillStyle=r; g.fillRect(0,0,w,h);
    ridge(g,w,h,.88,.03,3,1,'#15100f'); [['#e4572e',.3],['#f6a02d',.22],['#ffe08a',.12]].forEach(([c,k],l)=>{ g.fillStyle=c; for(let i=-1;i<2;i++){ const x=w/2+i*h*k*.35,H=h*k*(1.1+.3*Math.sin(t*9+i*2+l)); g.beginPath(); g.moveTo(x-h*k*.3,h*.84); g.quadraticCurveTo(x-h*k*.25,h*.84-H*.6,x+Math.sin(t*6+i)*h*.02,h*.84-H); g.quadraticCurveTo(x+h*k*.25,h*.84-H*.6,x+h*k*.3,h*.84); g.fill(); } }); g.fillStyle='#4a2f22'; g.fillRect(w/2-h*.2,h*.83,h*.4,h*.045); },
  city(g,t,w,h){ g.fillStyle=grad(g,h,'#22284f','#d2766b'); g.fillRect(0,0,w,h); for(let i=0;i<14;i++){ const x=i/14*w,H=h*(.3+.35*Math.abs(Math.sin(i*2.3))); g.fillStyle='#1a1d33'; g.fillRect(x,h*.88-H,w*.066,H); g.fillStyle='#ffd98a'; for(let k=0;k<12;k++) if((i*7+k*5)%3) g.fillRect(x+w*.01+(k%3)*w*.018,h*.9-H+Math.floor(k/3)*h*.06,w*.009,h*.022); } g.fillStyle='#11131f'; g.fillRect(0,h*.88,w,h); for(let i=0;i<5;i++) disc(g,w*((i*.22+t*.12)%1),h*.93,h*.012,i%2?'#ff5b4a':'#fff3c4'); },
  harbour(g,t,w,h){ SC.beach(g,t*.5+4,w,h); g.fillStyle='#6b4a35'; g.fillRect(0,h*.7,w*.6,h*.05); for(let i=0;i<5;i++) g.fillRect(w*(.05+i*.12),h*.7,w*.015,h*.25); },
  friend(g,t,w,h){ g.fillStyle=grad(g,h,'#7fb8ad','#3f7f7c'); g.fillRect(0,0,w,h); const x=w*.5,y=h*.45+Math.sin(t*4)*h*.012; g.fillStyle='#d8573c'; g.beginPath(); g.ellipse(x,h*1.02,h*.4,h*.36,0,0,TAU); g.fill(); disc(g,x,y-h*.05,h*.25,'#47291d'); disc(g,x,y+h*.02,h*.2,'#e0a884'); for(const d of[-1,1]) disc(g,x+d*h*.075,y,h*.02,'#2a1a14'); g.strokeStyle='#7d2f28'; g.lineWidth=h*.018; g.beginPath(); g.arc(x,y+h*.05,h*.08,.3,Math.PI-.3); g.stroke(); g.strokeStyle='#e0a884'; g.lineWidth=h*.07; g.lineCap='round'; g.beginPath(); g.moveTo(x+h*.35,h*.9); g.lineTo(x+h*(.42+Math.sin(t*7)*.07),h*.45); g.stroke(); },
};
const srcL=mk(640,360), srcP=mk(360,640);
function source(c,ct){ const s=c.portrait?srcP:srcL, g=s.getContext('2d'); g.setTransform(1,0,0,1,0,0); g.filter='none'; g.save();
  if(c.kind==='card'){ g.fillStyle=c.bg; g.fillRect(0,0,s.width,s.height); g.fillStyle='#fff'; g.textAlign='center'; g.textBaseline='middle'; g.font='600 58px system-ui'; g.fillText(c.text,s.width/2,s.height/2,s.width*.9); }
  else (SC[c.scene]||SC.city)(g,c.kind==='photo'?2:ct,s.width,s.height); g.restore(); return s; }
function clipPic(g,c,ct,W,H){ const s=source(c,ct), q=c.rot%180!==0, a=q?s.height/s.width:s.width/s.height, F=W/H;
  const f=[FX[c.fx][2],c.br!=100&&`brightness(${c.br/100})`,c.co!=100&&`contrast(${c.co/100})`,c.sa!=100&&`saturate(${c.sa/100})`].filter(Boolean).join(' ')||'none';
  const put=(cover,k=1)=>{ let w,h; if((a>F)===cover){h=H*k;w=h*a}else{w=W*k;h=w/a} g.save(); g.translate(W/2,H/2); g.rotate(c.rot*Math.PI/180); g.drawImage(s,-(q?h:w)/2,-(q?w:h)/2,q?h:w,q?w:h); g.restore(); };
  g.filter='none'; g.fillStyle='#000'; g.fillRect(0,0,W,H);
  if(Math.abs(a-F)<.02||c.fit==='crop'){ g.filter=f; put(true,c.fx==='soft'||c.fx==='dream'?1.02:1); }
  else { if(c.fit==='blur'){ g.filter=`blur(${H*.04}px) brightness(.65) ${f==='none'?'':f}`; put(true,1.2); } g.filter=f; put(false); }
  g.filter='none'; if(c.fx==='old'||c.fx==='noir'){ const v=g.createRadialGradient(W/2,H/2,H*.35,W/2,H/2,W*.62); v.addColorStop(0,'#0000'); v.addColorStop(1,'#000c'); g.fillStyle=v; g.fillRect(0,0,W,H); } }
const ratioN=()=>{ const [a,b]=S.P.ratio.split(':'); return a/b; };
const cv=mk(1280,720); let fa=mk(2,2), fb=mk(2,2);
const TX=(it,H)=>({plain:.07,box:.06,lower:.055,big:.13}[it.style]*it.size*H);
function itemBox(it,W=cv.width,H=cv.height){ if(it.kind==='overlay'){ const w=it.w*W; return {w,h:w*9/16*(it.scene==='cat'?1:1)}; } const g=cv.getContext('2d'); g.save(); g.font=`600 ${TX(it,H)}px system-ui`; const w=g.measureText(it.text||' ').width; g.restore(); return {w:w+TX(it,H)*.9,h:TX(it,H)*1.6}; }
const visible=time=>{ const v=S.P.items.map(it=>({it,a:itemStart(it)})).filter(o=>time>=o.a-1e-6&&time<o.a+o.it.dur); return [...v.filter(o=>o.it.kind==='overlay'),...v.filter(o=>o.it.kind==='text')]; };
function paint(){ if(S.empty||!S.P.clips.length) return; const R=ratioN(), H=R>=1?720:1080, W=Math.round(H*R); if(cv.width!==W||cv.height!==H){cv.width=W;cv.height=H;} const g=cv.getContext('2d');
  if(S.peek){ const c=clipBy(S.peek.id); if(c) clipPic(g,c,S.peek.ct,W,H); return; }
  const T=Math.min(S.time,total()-.001), L=lay(), l=at(T), prev=L[l.i-1], k=c=>x=>S.scrub&&c.kind==='video'?Math.floor(x/c.key)*c.key:x;   // scrubbing: nearest key frame
  const ct=o=>k(o.c)(o.c.in+(T-o.start)*o.c.speed);
  if(prev&&T<prev.end-1e-6&&tdur(l.i-1)){ const p=(T-l.start)/(prev.end-l.start), kind=prev.c.trans.kind; for(const x of[fa,fb]) if(x.width!==W||x.height!==H){x.width=W;x.height=H;} clipPic(fa.getContext('2d'),prev.c,ct(prev),W,H); clipPic(fb.getContext('2d'),l.c,ct(l),W,H); mix(g,kind,p,W,H); }
  else clipPic(g,l.c,ct(l),W,H);
  for(const {it,a} of visible(T)){ const e=T-a; let o=it.opacity/100; if(it.fadeIn) o*=Math.min(1,e/it.fadeIn+.02); if(it.fadeOut) o*=Math.min(1,(it.dur-e)/it.fadeOut); g.save(); g.globalAlpha=Math.max(0,o); const b=itemBox(it), x=it.x*W, y=it.y*H;
    if(it.kind==='overlay'){ const s=source({scene:it.scene,kind:'video'},S.scrub?Math.floor(e):e); g.drawImage(s,x-b.w/2,y-b.h/2,b.w,b.h); }
    else { if(it.style==='box'||it.style==='lower'){ g.fillStyle=it.style==='box'?'#000a':'#fff'; g.fillRect(x-b.w/2,y-b.h/2,b.w,b.h); } else { g.shadowColor='#000a'; g.shadowBlur=H*.015; } g.fillStyle=it.style==='lower'?'#182226':'#fff'; g.font=`600 ${TX(it,H)}px system-ui`; g.textAlign='center'; g.textBaseline='middle'; g.fillText(it.text,x,y); } g.restore(); } }
function mix(g,k,p,W,H){ g.globalAlpha=1; g.filter='none'; const A=(x=0)=>g.drawImage(fa,x,0),B=(x=0)=>g.drawImage(fb,x,0);
  if(k==='black'){ g.fillStyle='#000'; g.fillRect(0,0,W,H); g.globalAlpha=Math.abs(1-2*p); p<.5?A():B(); }
  else if(k==='slide'){ A(); B(W*(1-p)); } else if(k==='push'){ A(-W*p); B(W*(1-p)); }
  else if(k==='wipe'||k==='circle'){ A(); g.save(); g.beginPath(); k==='wipe'?g.rect(0,0,W*p,H):g.arc(W/2,H/2,Math.hypot(W,H)/2*p,0,TAU); g.clip(); B(); g.restore(); }
  else { if(k==='blur') g.filter=`blur(${Math.sin(p*Math.PI)*20}px)`; if(k==='zoom'){ const z=1+p*.6; g.drawImage(fa,W/2-W*z/2,H/2-H*z/2,W*z,H*z); } else A(); g.globalAlpha=p; B(); }
  g.globalAlpha=1; g.filter='none'; }
const tc=mk(160,90), cache=new Map();
function thumb(c,ct){ ct=c.kind==='video'?Math.round(ct):0; const k=[c.kind,c.scene,c.text,c.bg,c.portrait,ct,c.fx,c.rot,c.fit,c.br,c.co,c.sa].join('|'); if(!cache.has(k)){ if(cache.size>900) cache.clear(); clipPic(tc.getContext('2d'),c,ct,160,90); cache.set(k,tc.toDataURL('image/jpeg',.75)); } return cache.get(k); }
// Film strip: one picture per tile. sec = content seconds per pixel.
function film(c,width,height,from,sec){ const tw=height*16/9; let s=''; for(let x=0;x<width;x+=tw) s+=`<i style="width:${tw}px;background-image:url(${thumb(c,from+(x+tw/2)*sec)})"></i>`; return `<span class="film">${s}</span>`; }
function wave(seed,n=90){ let d=''; for(let i=0;i<n;i++){ const v=.15+.8*Math.abs(Math.sin(i*seed*.7)*Math.sin(i*.23+seed)*Math.cos(i*.071*seed)); d+=`M${i} ${(1-v)*10}V${(1+v)*10}`; } return `<svg class="wave" viewBox="0 0 ${n} 20" preserveAspectRatio="none"><path d="${d}"/></svg>`; }
