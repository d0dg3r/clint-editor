// PROTOTYPE: small pieces the variants may use. Layout lives in the variants on purpose.
const IC={play:'<path d="M7 5l12 7-12 7z" fill="currentColor"/>',pause:'<path d="M8 5v14M16 5v14" stroke-width="3"/>',plus:'<path d="M12 5v14M5 12h14"/>',text:'<path d="M5 7V5h14v2M12 5v14M9 19h6"/>',
overlay:'<rect x="3" y="5" width="18" height="14" rx="2"/><rect x="12" y="8" width="6" height="5" rx="1" fill="currentColor"/>',sound:'<path d="M9 18V6l10-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="16.5" cy="16" r="2.5"/>',
split:'<circle cx="6" cy="7" r="2.5"/><circle cx="6" cy="17" r="2.5"/><path d="M8 8.500l12 8M8 15.500l12-8"/>',del:'<path d="M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13"/>',undo:'<path d="M9 7L4 12l5 5M4 12h10a5 5 0 0 1 5 5v1"/>',redo:'<path d="M15 7l5 5-5 5M20 12H10a5 5 0 0 0-5 5v1"/>',
rotate:'<path d="M19 12a7 7 0 1 1-2-5M17 3v4h-4"/>',export:'<path d="M12 15V4M8 8l4-4 4 4M5 14v6h14v-6"/>',media:'<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M4 17l5-5 4 4 3-3 4 4"/><circle cx="16" cy="9" r="1.500"/>',
card:'<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M8 10h8M10 14h4"/>',pin:'<path d="M9 4h6l-1 6 3 3H7l3-3zM12 13v7"/>',close:'<path d="M6 6l12 12M18 6L6 18"/>',trans:'<path d="M3 6l9 6-9 6zM21 6l-9 6 9 6z"/>',
left:'<path d="M14 6l-6 6 6 6"/>',right:'<path d="M10 6l6 6-6 6"/>',grip:'<path d="M9 6v.1M15 6v.1M9 12v.1M15 12v.1M9 18v.1M15 18v.1" stroke-width="3"/>',cut:'<path d="M7 5v14M17 5v14M7 12h10"/>',look:'<circle cx="12" cy="12" r="8"/><path d="M12 4a8 8 0 0 0 0 16z" fill="currentColor"/>',photo:'<rect x="3" y="5" width="18" height="14" rx="2"/>'};
const ic=n=>`<svg class="ic" viewBox="0 0 24 24" aria-hidden="true">${IC[n]||''}</svg>`;
const btn=(act,icon,label,o={})=>`<button data-act="${act}" ${o.arg!==undefined?`data-arg="${o.arg}"`:''} class="${o.cls||''}" ${o.off?'disabled':''} ${o.bare?`title="${label}" aria-label="${label}"`:''} ${o.on!==undefined?`aria-pressed="${!!o.on}"`:''}>${icon?ic(icon):''}${o.bare?'':`<span>${label}</span>`}</button>`;
const undoBtns=()=>btn('undo','undo',t('undo'),{bare:1,off:!undoS.length})+btn('redo','redo',t('redo'),{bare:1,off:!redoS.length});
const exportBtn=()=>btn('export','export',t('export'),{cls:'primary'});
const playBtn=(cls='')=>btn('play',S.playing?'pause':'play',t(S.playing?'pause':'play'),{bare:1,cls:'playbtn '+cls});
const ratioSel=()=>`<select data-set="ratio" aria-label="${t('ratio')}" title="${t('ratio')}">${['16:9','4:3','1:1','9:16'].map(r=>`<option ${r===S.P.ratio?'selected':''}>${r}</option>`).join('')}</select>`;
const stage=()=>`<div class="stage"><div class="fit"></div></div>`;
const isSel=(k,id)=>S.sel&&S.sel.kind===k&&S.sel.id===id?' sel':'';

const rng=(label,key,min,max,step,val,out)=>`<label class="rng"><span>${label}</span><output>${out}</output><input type="range" data-set="${key}" min="${min}" max="${max}" step="${step}" value="${val}"></label>`;
const pct=(o,k,l,max=100)=>rng(l,k,0,max,1,o[k],Math.round(o[k])+' %');
const sec=(o,k,l,max,min=0)=>rng(l,k,min,max,.1,o[k],secs(+o[k]));
const seg=(key,opts,val)=>`<div class="seg">${opts.map(([v,l])=>`<button data-act="put" data-arg="${key}=${v}" aria-pressed="${v==val}">${l}</button>`).join('')}</div>`;
const fxGrid=c=>`<div class="fxgrid">${Object.keys(FX).map(f=>`<button data-act="put" data-arg="fx=${f}" aria-pressed="${c.fx===f}"><img src="${thumb({...c,fx:f},c.in+1)}" alt=""><span>${tl(FX[f])}</span></button>`).join('')}</div>`;
const sty=o=>seg('style',Object.keys(STY).map(k=>[k,tl(STY[k])]),o.style);
const trGrid=c=>`<div class="trgrid">${Object.keys(TR).map(k=>`<button data-act="settrans" data-arg="${c.id}:${k}" aria-pressed="${c.trans?.kind===k}"><b class="tr-${k}"></b><span>${tl(TR[k])}</span></button>`).join('')}</div>`;
const BG=['#1f5c63','#8a3b2e','#2f3e5c','#5b6b3a','#c79a3b','#161a1d'];
function sections(){ const s=S.sel,o=selObj(); if(!o) return null; const odd=Math.abs((!!o.portrait!==(o.rot%180!==0)?9/16:16/9)-ratioN())>.02;
  const corners=`<div class="corners">${[[.18,.22],[.82,.22],[.18,.78],[.82,.78]].map(([x,y],i)=>`<button data-act="corner" data-arg="${x},${y}" class="k${i}" aria-label="${t('corner')} ${i+1}" aria-pressed="${Math.abs(o.x-x)<.01&&Math.abs(o.y-y)<.01}"></button>`).join('')}</div>`;
  if(s.kind==='clip') return {icon:o.kind==='card'?'card':'media',title:o.kind==='card'?t('card'):o.name,list:[
    ['cut',t('cut'),(o.kind==='card'?`<input type="text" data-set="text" value="${esc(o.text)}" aria-label="${t('text')}"><h4>${t('background')}</h4><div class="sw">${BG.map(b=>`<button data-act="put" data-arg="bg=${b}" style="background:${b}" aria-label="${b}" aria-pressed="${o.bg===b}"></button>`).join('')}</div>`:'')
      +(o.kind==='video'?`<h4>${t('speed')}</h4>`+seg('speed',[[.5,'½×'],[1,'1×'],[1.5,'1½×'],[2,'2×'],[4,'4×']],o.speed):sec(o,'out',t('length'),15,.5))
      +(o.kind!=='card'?btn('rotate','rotate',t('rotate')):'')+(odd&&o.kind!=='card'?`<h4>${t('borders')}</h4>`+seg('fit',[['blur',t('blur')],['crop',t('crop')],['black',t('black')]],o.fit):'')],
    ['look',t('look'),fxGrid(o)+pct(o,'br',t('brightness'),200)+pct(o,'co',t('contrast'),200)+pct(o,'sa',t('saturation'),200)],
    ...(o.kind==='video'?[['audio',t('audio'),pct(o,'vol',t('volume'),200)+sec(o,'fadeIn',t('fadeIn'),5)+sec(o,'fadeOut',t('fadeOut'),5)]]:[])]};
  if(s.kind==='trans') return {icon:'trans',title:t('transition'),list:[['trans','',trGrid(o)+(o.trans?rng(t('length'),'trans.dur',.2,3,.1,o.trans.dur,secs(+o.trans.dur))+btn('del','del',t('remove')):'')]]};
  if(s.kind==='text') return {icon:'text',title:t('text'),list:[['cut',t('text'),`<input type="text" data-set="text" value="${esc(o.text)}" aria-label="${t('text')}"><h4>${t('style')}</h4>${sty(o)}`+rng(t('size'),'size',.5,2.5,.05,o.size,Math.round(o.size*100)+' %')+pct(o,'opacity',t('opacity'))],['look',t('length'),sec(o,'dur',t('length'),20,.5)+sec(o,'fadeIn',t('fadeIn'),3)+sec(o,'fadeOut',t('fadeOut'),3)]]};
  if(s.kind==='overlay') return {icon:'overlay',title:o.name,list:[['cut',t('position'),corners+rng(t('size'),'w',.1,1,.01,o.w,Math.round(o.w*100)+' %')+pct(o,'opacity',t('opacity'))+`<div class="row">${btn('order','',t('front'),{arg:1})}${btn('order','',t('back'),{arg:-1})}</div>`],['look',t('length'),sec(o,'dur',t('length'),20,.5)+sec(o,'fadeIn',t('fadeIn'),3)+sec(o,'fadeOut',t('fadeOut'),3)]]};
  return {icon:'sound',title:o.name,list:[['cut',t('volume'),pct(o,'vol',t('volume'),200)+sec(o,'fadeIn',t('fadeIn'),10)+sec(o,'fadeOut',t('fadeOut'),10)+`<label class="switch"><input type="checkbox" data-set="pin" ${o.pin?'checked':''}><span>${t('pin')}<small>${t('pinHint')}</small></span></label>`]]}; }
const panelHead=p=>`<div class="phead">${ic(p.icon)}<h3 data-label="${S.sel.id}">${esc(p.title)}</h3>${S.sel.kind==='trans'||'AD'.includes(S.variant)?'':btn('del','del',t('del'),{bare:1})}${btn('desel','close',t('close'),{bare:1})}</div>`;
