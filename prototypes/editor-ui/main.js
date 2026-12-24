// PROTOTYPE: rendering, dragging, playback, export stub and the variant bar.
const $=q=>document.querySelector(q), app=$('#app'), box=document.createElement('div'); box.className='objbox'; box.innerHTML='<b data-drag="objsize"></b>';
const v=()=>V[S.variant]; let soonT; const soon=()=>{ clearTimeout(soonT); soonT=setTimeout(render,0); };
function render(){ clearTimeout(soonT); const keep={}; document.querySelectorAll('[data-keep]').forEach(e=>keep[e.dataset.keep]=[e.scrollLeft,e.scrollTop]); if(!S.empty) S.time=Math.max(0,Math.min(S.time,total()));
  app.innerHTML=S.empty?empty():v().html(); document.querySelectorAll('[data-keep]').forEach(e=>{ const k=keep[e.dataset.keep]; if(k){e.scrollLeft=k[0];e.scrollTop=k[1];} });
  document.documentElement.dataset.theme=S.theme==='system'?(matchMedia('(prefers-color-scheme:dark)').matches?'dark':'light'):S.theme; document.documentElement.lang=S.lang; fit(); live(); modal(); proto(); }
function fit(){ const s=$('.stage'); if(!s) return; const f=s.firstElementChild, R=ratioN(), w=Math.min(s.clientWidth-32,(s.clientHeight-24)*R); f.style.width=w+'px'; f.style.height=w/R+'px'; cv.className='screen'; cv.dataset.drag='stage'; f.append(cv,box); }
function live(){ if(S.empty) return readout(); v().tick(); paint(); document.querySelectorAll('[data-time],[data-bubble]').forEach(e=>e.textContent=S.peek?secs(dur(clipBy(S.peek.id))):fmt(S.time,1)); document.body.classList.toggle('scrubbing',S.scrub);
  const o=S.sel&&(S.sel.kind==='text'||S.sel.kind==='overlay')&&visible(S.time).find(x=>x.it.id===S.sel.id); box.hidden=!o||S.playing; if(o){ const b=itemBox(o.it), W=cv.width,H=cv.height; Object.assign(box.style,{left:(o.it.x-b.w/W/2)*100+'%',top:(o.it.y-b.h/H/2)*100+'%',width:b.w/W*100+'%',height:b.h/H*100+'%'}); } readout(); }
const empty=()=>`<div class="win empty"><div class="drop">${ic('media')}<h1>${t('emptyT')}</h1><p>${t('emptyS')}</p><div class="row">${btn('add','plus',t('choose'),{arg:'media',cls:'primary'})}${btn('add','card',t('orCard'),{arg:'card'})}</div>${btn('sample','',t('openP')+': '+t('name'),{cls:'link'})}</div></div>`;

// Prototype bar and state readout, not part of the design
function proto(){ $('#proto').innerHTML=`<div>${btn('variant','left','previous variant',{arg:-1,bare:1})}<b>${S.variant} · ${tl(v().name)}</b>${btn('variant','right','next variant',{arg:1,bare:1})}</div><button data-act="lang">${S.lang.toUpperCase()}</button><button data-act="theme">${{system:'System',light:'Light',dark:'Dark'}[S.theme]}</button><button data-act="toggleempty">${S.empty?'Example project':'Empty project'}</button><code id="state"></code>`; readout(); }
function readout(){ const e=$('#state'); if(!e) return; const o=selObj(); e.textContent=S.empty?'no clips':`film ${fmt(total(),1)} · at ${fmt(S.time,1)}${S.scrub?' (key frame)':''} · clip ${at(S.time).i+1}/${S.P.clips.length} · ${o?S.sel.kind+' "'+(o.text||o.name)+'"':'nothing selected'} · undo ${undoS.length}`; }
let toastT; function toast(m,undo){ $('#toast').innerHTML=`<span>${m}</span>${undo?btn('undo','',t('undo')):''}`; $('#toast').className='on'; clearTimeout(toastT); toastT=setTimeout(()=>$('#toast').className='',5000); }

function modal(){ const e=S.exp; if(!e){ $('#modal').innerHTML=''; return; }
  $('#modal').innerHTML=`<div class="dlg" role="dialog" aria-label="${t('export')}">${e.p==null?`<h2>${t('export')}</h2><div class="presets">${EXP.map(([id,n,r,d,mb])=>`<button data-act="preset" data-arg="${id}" aria-pressed="${e.id===id}"><b>${n}</b><span>${tl(d)}</span><small>${r} · ~${mb} MB</small></button>`).join('')}</div><details><summary>${t('adv')}</summary>${`<div class="seg"><button aria-pressed="true">H.264</button><button>HEVC</button><button>AV1</button></div>`}</details><div class="row end">${btn('closeexp','',t('cancel'))}${btn('startexp','export',t('startExp'),{cls:'primary'})}</div>`
   :`<h2>${t(e.p<1?'exporting':'done')}</h2><progress value="${e.p}" max="1"></progress><div class="row end">${e.p<1?btn('closeexp','',t('cancel')):btn('closeexp','',t('close'))+btn('closeexp','',t('show'),{cls:'primary'})}</div>`}</div>`; }
function runExport(){ S.exp.p=0; modal(); const me=S.exp, h=setInterval(()=>{ if(S.exp!==me) return clearInterval(h); me.p=Math.min(1,me.p+.03); if(me.p>=1){ clearInterval(h); modal(); } else $('#modal progress').value=me.p; },90); }

const target=()=>S.variant==='C'?V.C.cur().c:(S.sel?.kind==='clip'?selObj():at(S.time).c);
const del=sel=>{ const n=removeSel(sel); if(n) toast(S.lang==='de'?`Clip und ${n} angeheftete${n>1?' Elemente':'s Element'} gelöscht`:`Clip and ${n} attached item${n>1?'s':''} deleted`,1); };
const ACT={
  add(a){ S.menu=false; S.playing=false; add(a); }, addtext(a){ add('text',{style:a,...(a==='lower'?{x:.25,y:.84}:a==='big'?{y:.5}:{})}); }, undo(){ hist(undoS,redoS); $('#toast').className=''; }, redo(){ hist(redoS,undoS); },
  play(){ if(S.time>=total()-.05) S.time=0; S.playing=!S.playing; S.hold=null; last=0; }, split(){ if(!splitAt()) toast(S.lang==='de'?'Hier ist kein Platz zum Teilen. Setz die Abspielposition mitten in einen Clip.':'No room to split here. Move the playhead into the middle of a clip.'); },
  del(){ del(S.sel); }, delcur(){ del({kind:'clip',id:V.C.cur().c.id}); }, desel(){ S.sel=null; }, sel(a){ const [kind,id]=a.split(':'); S.sel={kind,id}; S.menu=false; if(kind==='trans'){ const l=layOf(id); S.time=l.end-tdur(l.i)/2-.01; } else if(kind==='text'||kind==='overlay'){ const i=itemBy(id), s=itemStart(i); if(S.time<s||S.time>=s+i.dur) S.time=Math.min(total(),s+i.fadeIn); } },
  put(a){ push(); const i=a.indexOf('='), k=a.slice(0,i), x=a.slice(i+1), o=(S.sel?.kind&&S.sel.kind!=='trans'&&!(S.variant==='C'&&S.task==='look'&&k==='fx'))?selObj():target(); o[k]=k==='speed'?+x:x; },
  rotate(){ push(); const c=target(); c.rot=(c.rot+90)%360; }, settrans(a){ push(); const [id,k]=a.split(':'), c=clipBy(id); c.trans={kind:k,dur:c.trans?.dur||1}; { const l=layOf(id); S.time=Math.max(0,l.end-tdur(l.i)-.4); S.hold=null; S.playing=true; S.until=l.end+.4; last=0; } },
  corner(a){ push(); const [x,y]=a.split(','), o=selObj(); o.x=+x; o.y=+y; }, order(a){ push(); const l=S.P.items, i=l.indexOf(selObj()), ov=l.map((x,j)=>x.kind==='overlay'?j:-1).filter(j=>j>=0), j=ov[ov.indexOf(i)+ +a]; if(j!==undefined) [l[i],l[j]]=[l[j],l[i]]; },
  shift(a){ const l=V.C.cur(), off=S.time-l.start; moveClip(l.c.id,l.i+ +a); S.time=layOf(l.c.id).start+off+.001; }, tab(a){ S.tab=a; }, task(a){ S.task=a; S.sel=null; }, menu(){ S.menu=!S.menu; },
  export(){ S.exp={id:'1080p',p:null}; S.playing=false; }, preset(a){ S.exp.id=a; }, closeexp(){ S.exp=null; }, startexp(){ runExport(); },
  variant(a){ const k=Object.keys(V); setVariant(k[(k.indexOf(S.variant)+ +a+k.length)%k.length]); }, lang(){ S.lang=S.lang==='de'?'en':'de'; }, theme(){ S.theme={system:'light',light:'dark',dark:'system'}[S.theme]; },
  toggleempty(){ S.empty?ACT.sample():(S.P={...S.P,clips:[],items:[],sounds:[]},S.empty=true,S.sel=null,S.playing=false,S.time=0); undoS.length=redoS.length=0; }, sample(){ S.P=sample(); S.empty=false; S.time=3.2; S.sel=null; undoS.length=redoS.length=0; } };
function setVariant(x){ S.variant=V[x]?x:'A'; S.sel=null; S.menu=false; S.hold=null; S.lastCur=undefined; const u=new URL(location); u.searchParams.set('variant',S.variant); try{ history.replaceState(null,'',u); }catch{} }
function moveClip(id,to){ const C=S.P.clips, i=C.findIndex(c=>c.id===id); if(to===i) return; push(); const [c]=C.splice(i,1); C.splice(to,0,c); C[C.length-1].trans=null; }
addEventListener('click',e=>{ const b=e.target.closest('[data-act]'); if(b&&!b.disabled){ ACT[b.dataset.act](b.dataset.arg); render(); } else if(S.menu&&!e.target.closest('.menu')){ S.menu=false; render(); } });

// Settings: change the model live, redraw the interface afterwards so that sliders keep their grip
let editing=false;
addEventListener('input',e=>{ const el=e.target, k=el.dataset.set; if(el.dataset.view){ S.zoom=+el.value; const s=$('.strip'), z=$('[data-view]'); render(); return; } if(!k) return; if(!editing){ push(); editing=true; }
  if(k==='ratio'){ S.P.ratio=el.value; editing=false; return soon(); }
  const o=k.startsWith('cur.')?target():selObj(), kk=k.replace('cur.',''); if(k==='pin'){ if(el.checked)[o.pin,o.pinAt]=anchorAt(o.at); else { o.at=soundStart(o); o.pin=null; } editing=false; return soon(); }
  const val=el.type==='range'?+el.value:el.value; if(k==='trans.dur') o.trans.dur=val; else o[kk]=val; if(k==='text') document.querySelectorAll(`[data-label="${o.id}"]`).forEach(x=>{ if(x.tagName!=='H3') x.textContent=val; });
  const out=el.parentElement.querySelector('output'); if(out) out.textContent=/ s$/.test(out.textContent)?secs(val):Math.round(el.max<=3?val*100:val)+' %'; live(); });
addEventListener('change',e=>{ if(e.target.dataset.set){ editing=false; if(e.target.type==='range') soon(); } });
document.addEventListener('focusout',e=>{ if(e.target.dataset?.set==='text') setTimeout(()=>{ if(!D) render(); },250); });

// Dragging. A press without movement is a tap.
let D=null; const clamp=(x,a,b)=>Math.max(a,Math.min(b,x));
const seekF=(d,e)=>{ const r=d.el.getBoundingClientRect(); d.r??=[r.left,r.width]; S.time=clamp((e.clientX-d.r[0])/d.r[1],0,1)*total(); };
const pps=d=>d.data.pps?+d.data.pps:null, shiftFilm=(d,dx)=>pps(d)?d.a+dx/pps(d):v().tOf(v().xOf(d.a)+dx);
const trim=side=>({start(d){ push(); S.lock='AD'.includes(S.variant)?V.A.pps():0; const c=clipBy(d.id); if('BD'.includes(S.variant)) S.span=c.kind==='video'?c.src:Math.max(8,c.out*1.4); d.v=c[side]; S.hold=d.id; S.playing=false; if(S.variant!=='C') S.sel={kind:'clip',id:d.id}; },
  move(d,e,dx){ const c=clipBy(d.id), x=d.v+dx/d.data.cps; if(side==='in') c.in=clamp(x,0,c.out-.3*c.speed); else c.out=clamp(x,c.in+.3*c.speed,c.src); S.peek={id:d.id,ct:side==='in'?c.in:c.out-.05}; const l=layOf(d.id); S.time=side==='in'?l.start:Math.max(l.start,l.end-.05); render(); },
  end(d){ S.peek=null; S.lock=0; S.span=0; const l=layOf(d.id); S.hold=null; S.time=clamp(S.time,l.start+(tdur(l.i-1)||0),l.end-tdur(l.i)-.05); render(); }, tap(d){ S.sel={kind:'clip',id:d.id}; render(); }});
const DR={
  seek:{now:1,start(){ S.scrub=true; S.playing=false; S.hold=null; },move(d,e){ seekF(d,e); live(); },end(){ S.scrub=false; render(); }},
  clipseek:{now:1,start(d){ S.scrub=true; S.playing=false; d.off=d.el.parentElement.getBoundingClientRect().left; },move(d,e){ const l=layOf(d.id), ct=clamp((e.clientX-d.off)/d.data.k,l.c.in,l.c.out-.05); S.time=l.start+(ct-l.c.in)/l.c.speed; live(); },end(){ S.scrub=false; render(); }},
  pan:{start(d){ S.scrub=true; S.playing=false; S.hold=null; d.a=S.time; },move(d,e,dx){ S.time=clamp(d.a-dx/V.C.P,0,total()); live(); },end(){ S.scrub=false; render(); },
    tap(d,e){ if(!d.id){ S.sel=null; return render(); } S.hold=null; S.time=clamp((e.clientX-$('[data-belt]').getBoundingClientRect().left)/V.C.P,0,total()); const l=layOf(d.id); S.time=clamp(S.time,l.start,l.end-.05); S.sel={kind:'clip',id:at(S.time).c.id}; render(); }},
  clip:{start(d){ d.el.classList.add('lift'); d.mark=document.createElement('div'); d.mark.className='mark'; d.el.parentElement.append(d.mark); },
    move(d,e,dx){ d.el.style.transform=`translate(${dx}px,-8px)`; const P=d.el.parentElement.getBoundingClientRect(), others=[...document.querySelectorAll('[data-clip]')].filter(x=>x!==d.el).map(x=>x.getBoundingClientRect()); d.to=others.filter(r=>r.left+r.width/2<e.clientX).length; const r=others[d.to], q=others[d.to-1]; const pad=S.variant==='B'?23:1; d.mark.style.left=(r?r.left-pad:q?q.right+pad:0)-P.left+'px'; },
    end(d){ moveClip(d.id,d.to); S.sel={kind:'clip',id:d.id}; render(); },
    tap(d,e){ S.sel={kind:'clip',id:d.id}; const l=layOf(d.id), r=d.el.getBoundingClientRect(); if('AD'.includes(S.variant)) S.time=clamp(l.start+(e.clientX-r.left)/r.width*dur(l.c),l.start,l.end-.05); else if(at(S.time).c.id!==d.id) S.time=Math.min(l.start+(tdur(l.i-1)||0)+.05,l.end-.05); render(); }},
  trimL:trim('in'), trimR:trim('out'),
  item:{start(d){ push(); d.a=itemStart(itemBy(d.id)); S.lock='AD'.includes(S.variant)?V.A.pps():0; },move(d,e,dx){ moveItem(itemBy(d.id),shiftFilm(d,dx)); S.sel={kind:itemBy(d.id).kind,id:d.id}; render(); },end(d){ S.lock=0; const i=itemBy(d.id); S.time=itemStart(i)+i.fadeIn; render(); },tap(d){ ACT.sel(itemBy(d.id).kind+':'+d.id); render(); }},
  itemR:{start(d){ push(); d.a=itemBy(d.id).dur; },move(d,e,dx){ itemBy(d.id).dur=Math.max(.5,d.a+dx/(pps(d)||('AD'.includes(S.variant)?V.A.pps():V.C.P))); render(); }},
  sound:{start(d){ push(); d.a=soundStart(soundBy(d.id)); },move(d,e,dx){ moveSound(soundBy(d.id),shiftFilm(d,dx)); S.sel={kind:'sound',id:d.id}; render(); },tap(d){ S.sel={kind:'sound',id:d.id}; render(); }},
  soundR:{start(d){ push(); const s=soundBy(d.id); d.s=soundStart(s); d.a=d.s+s.dur; },move(d,e,dx){ soundBy(d.id).dur=Math.max(.5,shiftFilm(d,dx)-d.s); render(); }},
  stage:{hit(e){ const r=cv.getBoundingClientRect(), x=(e.clientX-r.left)/r.width, y=(e.clientY-r.top)/r.height; return visible(S.time).reverse().map(o=>o.it).find(i=>{ const b=itemBox(i); return Math.abs(x-i.x)<b.w/cv.width/2+.01&&Math.abs(y-i.y)<b.h/cv.height/2+.01; }); },
    start(d,e){ d.it=DR.stage.hit(d.down); if(d.it){ push(); d.o=[d.it.x,d.it.y]; S.sel={kind:d.it.kind,id:d.it.id}; S.playing=false; } },move(d,e,dx,dy){ if(!d.it) return; const it=itemBy(d.it.id); it.x=clamp(d.o[0]+dx/cv.clientWidth,0,1); it.y=clamp(d.o[1]+dy/cv.clientHeight,0,1); if(Math.abs(it.x-.5)<.012) it.x=.5; if(Math.abs(it.y-.5)<.012) it.y=.5; live(); },
    tap(d){ const i=DR.stage.hit(d.down); S.sel=i?{kind:i.kind,id:i.id}:null; render(); }},
  objsize:{start(d){ push(); const o=selObj(); d.k=o.kind==='text'?'size':'w'; d.v=o[d.k]; const b=itemBox(o); d.w=b.w*cv.clientWidth/cv.width; },move(d,e,dx){ selObj()[d.k]=clamp(d.v*(d.w+dx*2)/d.w,d.k==='w'?.08:.3,d.k==='w'?1:3); live(); }} };
addEventListener('pointerdown',e=>{ if(e.button) return; let el=e.target.closest('[data-drag],[data-act],input,select'); if(e.target===box) el=cv; if(!el||!el.dataset.drag) return; e.preventDefault(); if(document.activeElement!==document.body) document.activeElement.blur();
  D={el,id:el.dataset.id,data:{...el.dataset},h:DR[el.dataset.drag],down:e,moved:false}; if(D.h.now){ D.moved=true; D.h.start(D,e); D.h.move(D,e,0,0); } });
addEventListener('pointermove',e=>{ if(!D) return; const dx=e.clientX-D.down.clientX, dy=e.clientY-D.down.clientY; if(!D.moved){ if(Math.hypot(dx,dy)<4) return; D.moved=true; D.h.start?.(D,e); } D.h.move(D,e,dx,dy); });
const up=e=>{ if(!D) return; const d=D; D=null; if(d.moved) d.h.end?d.h.end(d,e):render(); else d.h.tap?.(d,e); }; addEventListener('pointerup',up); addEventListener('pointercancel',up);

addEventListener('keydown',e=>{ if(e.target.matches('input[type=text],select,textarea,[contenteditable]')||S.exp) { if(e.key==='Escape'){ S.exp=null; render(); } return; } const k=e.key;
  if(k==='ArrowLeft'||k==='ArrowRight'){ if(e.target.matches('input')) return; ACT.variant(k==='ArrowLeft'?-1:1); } else if(S.empty) return; else if(k===' '){ e.preventDefault(); ACT.play(); } else if(k==='Delete'||k==='Backspace'){ if(!S.sel) return; ACT.del(); } else if((e.ctrlKey||e.metaKey)&&k.toLowerCase()==='z') e.shiftKey?ACT.redo():ACT.undo(); else if(k==='s'&&!e.ctrlKey) ACT.split(); else if(k==='Escape') S.sel=null; else return; render(); });
addEventListener('dragover',e=>e.preventDefault());
addEventListener('drop',e=>{ e.preventDefault(); for(const f of e.dataTransfer.files){ if(f.type.startsWith('audio')) add('sound',{name:f.name}); else add('media',f.type.startsWith('image')?{name:f.name,kind:'photo',src:60,out:4}:{name:f.name}); } render(); });
let last=0; function loop(n){ if(S.playing){ if(last) S.time+=Math.min(.1,(n-last)/1000); last=n; const end=S.until||total(); if(S.time>=end){ S.time=Math.min(end,total()); S.playing=false; S.until=0; render(); } else live(); } else { last=0; S.until=0; } requestAnimationFrame(loop); }
addEventListener('resize',render); matchMedia('(prefers-color-scheme:dark)').addEventListener('change',render);
setVariant(new URLSearchParams(location.search).get('variant')||'D'); render(); requestAnimationFrame(loop);
