// PROTOTYPE variant D, the chosen one: A plus the trim bar from B. The bar shows the whole source of the selected clip.
// Texts and overlays stay in A's lanes, so the bar does not repeat them.
V.D={ ...V.A, name:['Alles im Blick + Kürzen','Everything in view + trim'],
  bar(){ if(S.sel?.kind!=='clip') return ''; const o=layOf(S.sel.id), c=o.c, span=S.span||(c.kind==='video'?c.src:Math.max(8,c.out*1.4)), w=innerWidth-150, k=w/span, h=s=>`<b class="${s==='L'?'hl':'hr'}" data-drag="trim${s}" data-id="${c.id}" data-cps="${k}"></b>`;
    return `<div class="trim"><div class="tl"><b data-label="${c.id}">${esc(c.kind==='card'?c.text:c.name)}</b><small>${secs(dur(c))}</small></div><div style="width:${w}px"><div class="src">${film(c,w,46,0,1/k)}<s style="left:0;width:${c.in*k}px"></s><s style="left:${c.out*k}px;right:0"></s>
      <div class="keep" data-drag="clipseek" data-id="${c.id}" data-k="${k}" style="left:${c.in*k}px;width:${(c.out-c.in)*k}px">${h('L')}${h('R')}</div><div class="ph" data-tph data-in="${c.in}" data-start="${o.start}" data-sp="${c.speed}" data-k="${k}"></div></div></div></div>`; },
  html(){ return V.A.html().replace('<div class="strip"',()=>V.D.bar()+'<div class="strip"'); },
  tick(){ V.A.tick(); const h=document.querySelector('[data-tph]'); if(!h) return; const d=h.dataset; h.style.left=(S.peek?S.peek.ct:+d.in+(S.time-d.start)*d.sp)*d.k+'px'; h.hidden=!S.peek&&at(S.time).c.id!==S.sel?.id; } };
