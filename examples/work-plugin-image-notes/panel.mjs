// The viewer grants one local raster per invocation. Never retain the reference in storage or DOM.
const $=id=>document.getElementById(id);
const words={title:['Image notes','图片标注'],language:['中文','English'],claim:['Check selection','核对选择'],load:['Read these pixels','读取这张图片'],clear:['Clear','清空'],
  hint:['Choose Annotate in the local viewer. Check dimensions before reading. Click a pixel to pin a note. Nothing is saved.','先在本机图片查看器点标注。核对尺寸后读取，点击像素添加标记。内容不会保存。'],
  waiting:['Waiting for the host','等待宿主'],ready:['Choose an image first','请先选择图片'],check:['Selected image','已选图片'],busy:['Reading…','读取中…'],
  loaded:['Temporary view · clears automatically','临时预览 · 到期自动清空'],closed:['Cleared. Reopen for a new selection.','已清空，请重新打开后选择。'],
  denied:['Unavailable, expired or too large. Reopen and check access.','不可用、过期或超限，请重新打开并检查授权。'],
  add:['Add note','添加标记'],undo:['Undo','撤销'],note:['Local note','本地标注']};
// 24 KiB is the protocol chunk ceiling. Limit the sample to one megapixel and the 30 s invocation lifetime.
const maxSide=4096,maxPixels=1024*1024,chunkBytes=24*1024,lifetime=30000,maxNotes=24;
let zh=navigator.language.startsWith('zh'),manualLocale=false,scope,closed=false,timer,until,selection,buffer,point,status='waiting';
const tr=k=>words[k][Number(zh)],notes=[];
function paint(){
  document.documentElement.lang=zh?'zh-CN':'en';
  for(const n of document.querySelectorAll('[data-t]'))n.textContent=tr(n.dataset.t);
  $('note').placeholder=tr('note');$('note').setAttribute('aria-label',tr('note'));
  $('status').textContent=tr(status)+(selection?` · ${selection.width} × ${selection.height}`:'');
  $('claim').disabled=status!=='ready';$('load').disabled=status!=='check';$('editor').hidden=status!=='loaded';
  $('point').textContent=point?`(${point.x}, ${point.y})`:'';
  $('add').disabled=!point||!$('note').value.trim()||notes.length>=maxNotes;$('undo').disabled=!notes.length;
  $('notes').replaceChildren();$('markers').replaceChildren();
  notes.forEach(({x,y,text},i)=>{
    const row=document.createElement('li');row.textContent=`(${x}, ${y}) · ${text}`;$('notes').append(row);
    const pin=document.createElement('span');pin.className='pin';pin.textContent=String(i+1);
    pin.style.left=`${100*(x+.5)/$('image').width}%`;pin.style.top=`${100*(y+.5)/$('image').height}%`;$('markers').append(pin);
  });
}
function clear(reason='closed'){
  if(closed)return;closed=true;clearTimeout(timer);scope?.dispose();
  selection=undefined;buffer?.fill(0);buffer=undefined;notes.length=0;point=undefined;$('note').value='';
  $('image').width=$('image').height=0;status=reason;paint();
}
function check(ok){if(!ok||closed||scope.signal.aborted||performance.now()>=until)throw Error('expired');}
async function claim(){
  status='busy';paint();until=performance.now()+lifetime;timer=setTimeout(()=>clear(),lifetime);
  try{
    const result=await scope.call('claim',{},lifetime),c=result?.context;
    check(result?.action==='annotate'&&result.slot==='image.viewer.actions'&&c?.kind==='image');
    const {width,height,size,reference}=c;
    check([width,height].every(n=>Number.isInteger(n)&&n>0&&n<=maxSide)&&width*height<=maxPixels&&size===4*width*height);
    check(typeof reference==='string'&&/^[0-9a-f]{64}$/.test(reference));
    selection={width,height,size,reference};status='check';paint();
  }catch{clear('denied');}
}
async function load(){
  try{
    check(selection);status='busy';paint();
    const {width,height,size}=selection;
    buffer=new Uint8ClampedArray(size);
    let offset=0;
    while(offset<size){
      check(selection);
      const raw=await scope.call('pixels',{reference:selection.reference,offset},lifetime);
      const length=Math.min(chunkBytes,size-offset);
      check(raw&&raw.next===offset+length&&raw.done===(raw.next===size)&&typeof raw.base64==='string'&&raw.base64.length===4*Math.ceil(length/3));
      const bytes=atob(raw.base64);check(bytes.length===length&&btoa(bytes)===raw.base64);
      for(let i=0;i<length;i+=4){
        buffer[offset+i]=bytes.charCodeAt(i+2);buffer[offset+i+1]=bytes.charCodeAt(i+1);
        buffer[offset+i+2]=bytes.charCodeAt(i);buffer[offset+i+3]=bytes.charCodeAt(i+3);
      }
      offset=raw.next;
    }
    check(selection);selection=undefined;
    const canvas=$('image');canvas.width=width;canvas.height=height;
    canvas.getContext('2d').putImageData(new ImageData(buffer,width,height),0,0);
    buffer.fill(0);buffer=undefined;status='loaded';paint();
  }catch{clear('denied');}
}
function click(id,fn){$(id).onclick=e=>{if(e.isTrusted&&!closed&&!$(id).disabled)fn(e);};}
click('claim',claim);click('load',load);click('clear',()=>clear());click('language',()=>{manualLocale=true;zh=!zh;paint();});
click('image',e=>{
  if(status!=='loaded')return;
  const el=$('image'),bounds=el.getBoundingClientRect();
  const x=Math.floor((e.clientX-bounds.left)*el.width/bounds.width),y=Math.floor((e.clientY-bounds.top)*el.height/bounds.height);
  if(x>=0&&x<el.width&&y>=0&&y<el.height){point={x,y};paint();$('note').focus();}
});
$('note').oninput=paint;
click('add',()=>{const text=$('note').value.trim();if(point&&text&&text.length<=120&&notes.length<maxNotes){notes.push({...point,text});point=undefined;$('note').value='';paint();}});
click('undo',()=>{notes.pop();paint();});
window.addEventListener('work-ready',({detail:client})=>{
  if(closed)return;
  scope=client.scope();status='ready';
  scope.effect(()=>client.theme.subscribe(theme=>{
    if(theme.locale&&!manualLocale)zh=theme.locale==='zh-CN';
    if(theme.mode)document.documentElement.style.colorScheme=theme.mode;
    for(const [k,v] of Object.entries(theme.values))document.documentElement.style.setProperty(k,v);paint();
  }));
},{once:true});
window.addEventListener('pagehide',()=>clear(),{once:true});
document.addEventListener('visibilitychange',()=>{if(document.hidden&&until)clear();});paint();
