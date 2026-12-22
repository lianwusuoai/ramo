(()=>{
const all=(s,e=document)=>[...e.querySelectorAll(s)],one=s=>document.querySelector(s);
const mains=all('main'),tabs=all('.tab');let now=0;
const box=(e,m)=>{const a=e.getBoundingClientRect(),b=m.getBoundingClientRect(),z=+m.dataset.zoom||1;return{l:(a.left-b.left)/z,r:(a.right-b.left)/z,y:((a.top+a.bottom)/2-b.top)/z}};
const line=(svg,d,color,width,dash)=>{const p=document.createElementNS('http://www.w3.org/2000/svg','path');p.setAttribute('d',d);p.setAttribute('fill','none');p.setAttribute('stroke',color);p.setAttribute('stroke-width',width);if(dash)p.setAttribute('stroke-dasharray',dash);svg.append(p)};
function draw(){
 const map=mains[now]&&mains[now].querySelector('.map');if(!map)return;
 const svg=map.querySelector('svg');svg.replaceChildren();svg.setAttribute('width',map.scrollWidth);svg.setAttribute('height',map.scrollHeight);
 for(const li of all('li',map)){
  const up=li.parentElement.closest('li');if(!up||!li.offsetParent)continue;
  const a=box(up.querySelector('.t'),map),b=box(li.querySelector('.t'),map),m=(a.r+b.l)/2;
  line(svg,`M${a.r} ${a.y}C${m} ${a.y} ${m} ${b.y} ${b.l} ${b.y}`,li.dataset.line||'#888',li.dataset.width||1);
 }
 for(const r of all('.rel',map)){
  const f=document.getElementById(r.dataset.from),t=document.getElementById(r.dataset.to),ok=f&&t&&f.offsetParent&&t.offsetParent;
  r.style.display=ok?'':'none';if(!ok)continue;
  const a=box(f,map),b=box(t,map),x=Math.max(a.r,b.r)+60;
  line(svg,`M${a.r} ${a.y}C${x} ${a.y} ${x} ${b.y} ${b.r} ${b.y}`,'#e0703a',1.5,'5 4');
  r.style.left=(a.r+b.r+6*x)/8+'px';r.style.top=(a.y+b.y)/2+'px';
 }
}
function show(i){now=i;mains.forEach((m,k)=>m.hidden=k!==i);tabs.forEach((t,k)=>t.classList.toggle('on',k===i));draw()}
const open=e=>{for(let li=e.closest('li').parentElement.closest('li');li;li=li.parentElement.closest('li'))li.classList.remove('folded')};
function go(id){const e=document.getElementById(id);if(!e)return;show(mains.indexOf(e.closest('main')));open(e);draw();e.scrollIntoView({block:'center',inline:'center'})}
tabs.forEach((t,i)=>t.onclick=()=>show(i));
all('.fold').forEach(b=>b.onclick=()=>{b.parentElement.classList.toggle('folded');draw()});
one('#open').onclick=()=>{all('li',mains[now]).forEach(l=>l.classList.remove('folded'));draw()};
one('#close').onclick=()=>{all('.tree>li>ul>li',mains[now]).forEach(l=>l.querySelector('ul')&&l.classList.add('folded'));draw()};
let hits=[],at=0;const find=one('#find'),count=one('#count');
const step=()=>{count.textContent=hits.length?`${at+1}/${hits.length}`:find.value?'0':'';if(hits.length)go(hits[at].id)};
find.oninput=()=>{all('.hit').forEach(e=>e.classList.remove('hit'));const q=find.value.trim().toLowerCase();hits=q?all('.t').filter(e=>e.textContent.toLowerCase().includes(q)):[];hits.forEach(e=>e.classList.add('hit'));at=0;step()};
find.onkeydown=e=>{if(e.key==='Enter'&&hits.length){at=(at+(e.shiftKey?hits.length-1:1))%hits.length;step()}};
all('a[href^="#t-"]').forEach(a=>a.onclick=e=>{e.preventDefault();go(a.getAttribute('href').slice(1))});
all('details').forEach(d=>d.ontoggle=draw);
mains.forEach(m=>{let from;m.onpointerdown=e=>{if(!e.target.closest('.t,button')&&e.pointerType==='mouse')from=[e.clientX+m.scrollLeft,e.clientY+m.scrollTop]};
 m.onpointermove=e=>{if(from){m.scrollLeft=from[0]-e.clientX;m.scrollTop=from[1]-e.clientY}};
 m.onpointerup=m.onpointerleave=()=>from=null;
 let z=1;m.addEventListener('wheel',e=>{if(!e.ctrlKey&&!e.metaKey)return;e.preventDefault();z=Math.min(3,Math.max(.2,z*(e.deltaY<0?1.1:.9)));const map=m.querySelector('.map');map.style.zoom=map.dataset.zoom=z;draw()},{passive:false})});
addEventListener('resize',draw);addEventListener('load',draw);show(0);
})();
