// PROTOTYPE: in-memory project, just enough of ADR 0001 to make the drafts behave.
const L10N = {
  add:['Hinzufügen','Add'], media:['Videos & Fotos','Videos & photos'], card:['Titelkarte','Title card'], text:['Text','Text'],
  overlay:['Einblendung','Overlay'], sound:['Sound','Sound'], export:['Film exportieren','Export film'], undo:['Rückgängig','Undo'], redo:['Wiederholen','Redo'],
  split:['Teilen','Split'], del:['Löschen','Delete'], rotate:['Drehen','Rotate'], zoom:['Zoom','Zoom'], play:['Abspielen','Play'], pause:['Pause','Pause'],
  speed:['Tempo','Speed'], length:['Dauer','Length'], volume:['Lautstärke','Volume'], fadeIn:['Einblenden','Fade in'], fadeOut:['Ausblenden','Fade out'],
  look:['Look','Look'], brightness:['Helligkeit','Brightness'], contrast:['Kontrast','Contrast'], saturation:['Sättigung','Saturation'],
  borders:['Leere Ränder','Empty borders'], blur:['Unscharf','Blurred'], crop:['Zuschneiden','Crop'], black:['Schwarz','Black'],
  opacity:['Deckkraft','Opacity'], size:['Größe','Size'], corner:['Ecke','Corner'], front:['Nach vorn','Bring forward'], back:['Nach hinten','Send back'],
  pin:['An Clip anheften','Pin to clip'], pinHint:['Wandert mit dem Clip mit, wenn du ihn verschiebst.','Moves along when you move the clip.'],
  transition:['Übergang','Transition'], remove:['Entfernen','Remove'], none:['Keiner','None'], background:['Hintergrund','Background'], style:['Stil','Style'],
  clip:['Clip','Clip'], cut:['Schnitt','Cut'], picture:['Bild','Picture'], audio:['Ton','Audio'], close:['Schließen','Close'], effect:['Effekt','Effect'],
  tClips:['Clips','Clips'], tLook:['Look & Übergänge','Look & transitions'], tText:['Texte & Einblendungen','Texts & overlays'], tSound:['Sound','Sound'],
  earlier:['Nach links','Move left'], later:['Nach rechts','Move right'], seamHint:['Klick auf + zwischen zwei Clips','Click + between two clips'],
  emptyT:['Womit beginnt dein Film?','What does your film start with?'], emptyS:['Zieh Videos, Fotos oder Musik hierher.','Drop videos, photos or music here.'],
  choose:['Dateien auswählen','Choose files'], orCard:['Mit Titelkarte beginnen','Start with a title card'], openP:['Projekt öffnen','Open project'],
  name:['Sommer am See','Summer at the lake'], ratio:['Seitenverhältnis','Aspect ratio'], music:['Musik','Music'], noise:['Geräusch','Noise'],
  saved:['Automatisch gespeichert','Saved automatically'], cancel:['Abbrechen','Cancel'], startExp:['Exportieren','Export'], adv:['Erweitert','Advanced'],
  exporting:['Film wird exportiert','Exporting film'], done:['Dein Film ist fertig','Your film is ready'], show:['Im Ordner zeigen','Show in folder'],
  current:['Aktueller Clip','Current clip'], position:['Position','Position'],
};
const FX = {none:['Ohne','None',''],bw:['Schwarzweiß','Black & white','grayscale(1)'],sepia:['Sepia','Sepia','sepia(.9)'],warm:['Warm','Warm','sepia(.35) saturate(1.4)'],
  cool:['Kühl','Cool','hue-rotate(18deg) saturate(.75) brightness(1.06)'],vivid:['Kräftig','Vivid','saturate(1.9) contrast(1.1)'],faded:['Verblasst','Faded','contrast(.75) brightness(1.15) saturate(.65)'],
  noir:['Film noir','Film noir','grayscale(1) contrast(1.7) brightness(.85)'],old:['Alter Film','Old film','sepia(.7) contrast(1.15)'],soft:['Weich','Soft','blur(3px)'],dream:['Traum','Dream','brightness(1.2) saturate(1.3) blur(1.5px)']};
const TR = {fade:['Überblenden','Fade'],black:['Über Schwarz','Through black'],wipe:['Wischen','Wipe'],slide:['Hereinschieben','Slide in'],push:['Verschieben','Push'],circle:['Kreis','Circle'],zoom:['Zoom','Zoom'],blur:['Unschärfe','Blur']};
const STY = {plain:['Schlicht','Plain'],box:['Kasten','Box'],lower:['Bauchbinde','Lower third'],big:['Groß','Big']};
const EXP = [['1080p','Full HD','1920 × 1080',['Für Fernseher und YouTube','For TV and YouTube'],86],['4K','4K','3840 × 2160',['Beste Qualität, große Datei','Best quality, large file'],310],
  ['v','9:16','1080 × 1920',['Hochformat fürs Handy','Vertical, for phones'],84],['s','720p','1280 × 720',['Klein, zum Verschicken','Small, for sending'],19]];

const S = { variant:'A', lang:'de', theme:'system', empty:false, sel:null, time:3.2, playing:false, scrub:false, peek:null, zoom:1, task:'clips', tab:'cut', menu:false, exp:null, P:null };
const t = k => (L10N[k]||[k,k])[S.lang==='de'?0:1], tl = a => a[S.lang==='de'?0:1];
let uid = 100; const nid = () => 'n'+(++uid);
const mkClip = o => ({id:nid(),kind:'video',scene:'beach',src:20,in:0,out:6,speed:1,rot:0,fit:'blur',vol:100,fadeIn:0,fadeOut:0,fx:'none',br:100,co:100,sa:100,trans:null,bg:'#264653',key:1,...o});
const mkItem = o => ({id:nid(),kind:'text',at:0,dur:3,x:.5,y:.8,w:.3,size:1,opacity:100,fadeIn:.4,fadeOut:.4,style:'plain',...o});
const mkSound = o => ({id:nid(),at:0,dur:10,vol:70,fadeIn:0,fadeOut:0,pin:null,seed:1,...o});
function sample(){ return { ratio:'16:9',
  clips:[ mkClip({id:'c1',kind:'card',name:'Titel',text:'Sommer am See',src:60,out:3.5,bg:'#1f5c63',trans:{kind:'fade',dur:1}}),
    mkClip({id:'c2',name:'strand.mp4',scene:'beach',in:1,out:9,src:14}),
    mkClip({id:'c3',name:'berge.mp4',scene:'mountain',in:2,out:8.5,src:18,trans:{kind:'wipe',dur:1}}),
    mkClip({id:'c4',name:'katze_handy.mp4',scene:'cat',portrait:true,in:0,out:5,src:9}),
    mkClip({id:'c5',kind:'photo',name:'wald.jpg',scene:'forest',src:60,out:4,trans:{kind:'fade',dur:1}}),
    mkClip({id:'c6',name:'lagerfeuer.mp4',scene:'fire',in:3,out:12,src:25,key:4}) ],
  items:[ mkItem({id:'t1',anchor:'c2',at:2,dur:3.5,text:'Tag 1: Ankunft',style:'lower',x:.27,y:.84}),
    mkItem({id:'o1',kind:'overlay',anchor:'c3',at:3,dur:4,scene:'friend',name:'anna.mp4',x:.82,y:.22,w:.28}),
    mkItem({id:'o2',kind:'overlay',anchor:'c3',at:5,dur:3,scene:'cat',name:'katze2.mp4',x:.18,y:.22,w:.28}),
    mkItem({id:'t2',anchor:'c6',at:5,dur:4,text:'Bis nächstes Jahr!',style:'big',x:.5,y:.45}) ],
  sounds:[ mkSound({id:'s1',name:'gitarre.mp3',at:0,dur:39,seed:3,fadeOut:2}), mkSound({id:'s2',name:'wellen.wav',at:2.5,dur:7,seed:7,vol:40,pin:'c2',pinAt:1}) ] }; }
S.P = sample();

const dur = c => (c.out-c.in)/c.speed;
const clipBy = id => S.P.clips.find(c=>c.id===id), itemBy = id => S.P.items.find(c=>c.id===id), soundBy = id => S.P.sounds.find(c=>c.id===id);
function tdur(i){ const a=S.P.clips[i], b=S.P.clips[i+1]; return a&&b&&a.trans ? Math.min(a.trans.dur, dur(a)/2, dur(b)/2) : 0; }
function lay(){ let s=0; return S.P.clips.map((c,i)=>{ const o={c,i,start:s,end:s+dur(c)}; s=o.end-tdur(i); return o; }); }
const total = () => { const l=lay(); return l.length?l[l.length-1].end:0; };
const layOf = id => lay().find(l=>l.c.id===id);
const at = time => { const l=lay(); return [...l].reverse().find(x=>x.start<=time+1e-6)||l[0]; };
const toFilm = (l,ct) => l.start+(ct>=l.c.in&&ct<l.c.out ? ct-l.c.in : 0)/l.c.speed;   // trimmed away: the clip's new start
const itemStart = it => toFilm(layOf(it.anchor), it.at);
const soundStart = s => s.pin&&clipBy(s.pin) ? toFilm(layOf(s.pin), s.pinAt) : s.at;
function anchorAt(film){ const l=at(Math.max(0,Math.min(film,total()-.05))); return [l.c.id, Math.min(l.c.out-.05,l.c.in+Math.max(0,film-l.start)*l.c.speed)]; }
const moveItem = (it,film) => { [it.anchor,it.at]=anchorAt(film); };
const moveSound = (s,film) => { film=Math.max(0,film); s.at=film; if(s.pin)[s.pin,s.pinAt]=anchorAt(film); };
function rows(list,startOf){ const out=[]; list.forEach(it=>{ const a=startOf(it),b=a+it.dur; let r=0; out.forEach(o=>{ if(a<o.b&&b>o.a) r=Math.max(r,o.r+1); }); out.push({it,a,b,r}); }); return out; }
const selObj = () => { const s=S.sel; return !s?null: s.kind==='clip'||s.kind==='trans'?clipBy(s.id): s.kind==='sound'?soundBy(s.id):itemBy(s.id); };
const fmt = (x,d) => { x=Math.max(0,x); const m=Math.floor(x/60), s=x-m*60; return m+':'+(d?s.toFixed(1).padStart(4,'0'):String(Math.floor(s)).padStart(2,'0')); };
const secs = x => x.toFixed(1).replace('.',S.lang==='de'?',':'.')+' s';
const esc = s => String(s??'').replace(/[&<>"]/g,m=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;'}[m]));

const undoS=[], redoS=[];
const push = () => { undoS.push(JSON.stringify(S.P)); if(undoS.length>100) undoS.shift(); redoS.length=0; };
function hist(from,to){ if(!from.length) return; to.push(JSON.stringify(S.P)); S.P=JSON.parse(from.pop()); if(!selObj()) S.sel=null; S.empty=!S.P.clips.length; S.time=Math.min(S.time,total()); }

function splitAt(){ const l=at(S.time), ct=l.c.in+(S.time-l.start)*l.c.speed; if(ct-l.c.in<.2||l.c.out-ct<.2) return false; push();
  const b={...JSON.parse(JSON.stringify(l.c)),id:nid(),in:ct}; l.c.out=ct; l.c.trans=null; S.P.clips.splice(l.i+1,0,b);
  S.P.items.forEach(i=>{ if(i.anchor===l.c.id&&i.at>=ct) i.anchor=b.id; }); S.P.sounds.forEach(s=>{ if(s.pin===l.c.id&&s.pinAt>=ct) s.pin=b.id; });
  if(S.sel?.kind==='clip') S.sel={kind:'clip',id:b.id}; return true; }
function removeSel(sel){ if(!sel) return 0; push(); let n=0; const P=S.P;
  if(sel.kind==='trans') clipBy(sel.id).trans=null;
  else if(sel.kind==='sound') P.sounds=P.sounds.filter(s=>s.id!==sel.id);
  else if(sel.kind==='clip'){ n=P.items.filter(i=>i.anchor===sel.id).length+P.sounds.filter(s=>s.pin===sel.id).length;
    P.clips=P.clips.filter(c=>c.id!==sel.id); P.items=P.items.filter(i=>i.anchor!==sel.id); P.sounds=P.sounds.filter(s=>s.pin!==sel.id); if(P.clips.length) P.clips[P.clips.length-1].trans=null; }
  else P.items=P.items.filter(i=>i.id!==sel.id);
  S.sel=null; if(!P.clips.length){ S.empty=true; S.time=0; } S.time=Math.min(S.time,total()); return n; }
const POOL=[{name:'stadt.mp4',scene:'city',src:16},{name:'see.jpg',scene:'beach',kind:'photo',src:60,out:4},{name:'wanderung.mp4',scene:'mountain',src:22},{name:'hafen.mp4',scene:'harbour',src:12}]; let pool=0;
function add(kind,extra={}){ push(); const P=S.P, idx=P.clips.length?at(S.time).i+1:0;
  if(kind==='media'||kind==='card'){ const c=mkClip(kind==='card'?{kind:'card',name:'Titel',text:S.lang==='de'?'Neuer Titel':'New title',src:60,out:3,bg:'#1f5c63',...extra}:{...POOL[pool++%POOL.length],...extra});
    P.clips.splice(idx,0,c); if(idx>0&&P.clips[idx-1].trans&&!P.clips[idx+1]) P.clips[idx-1].trans=null; S.empty=false; S.sel={kind:'clip',id:c.id}; S.time=layOf(c.id).start+tdur(idx-1); return; }
  if(!P.clips.length) return;
  if(kind==='sound'){ const s=mkSound({name:S.lang==='de'?'neuer_sound.mp3':'new_sound.mp3',at:S.time,dur:8,seed:++uid%9+1,...extra}); P.sounds.push(s); S.sel={kind:'sound',id:s.id}; return; }
  const [anchor,a]=anchorAt(S.time); const it=mkItem({kind,anchor,at:a,...(kind==='text'?{text:S.lang==='de'?'Dein Text':'Your text'}:{scene:'friend',name:'anna.mp4',x:.82,y:.78,w:.28}),...extra});
  P.items.push(it); S.sel={kind,id:it.id}; S.time=Math.min(S.time+(it.fadeIn||0),total()); }
