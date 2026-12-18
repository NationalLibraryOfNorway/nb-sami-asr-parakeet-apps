"use strict";
// Keep the preview selection independent of the file the recognizer is reading.
// Native code owns paths. All IPC and transcript links use queue positions.
let files=[], selectedFile=0, processing=-1, arranging=null, previewPending=false;
const multiple=()=>files.length>1;
const continuous=()=>multiple()&&$("continuous").checked;
const displayTime=(s,key="start")=>s[key]+(continuous()?files[s.fileIndex].offset:0);
// Each recognition session starts speaker numbers at one. Use disjoint
// numbers in a combined transcript without inferring identity across files.
function displaySpeaker(s){
  return s.speaker&&continuous()?s.speaker+files[s.fileIndex].speakerOffset:s.speaker;
}
const fileSize=file=>file.size<1048576?
  t("smallFileSize",{size:Math.ceil(file.size/1024).toLocaleString(language)}):
  t("fileSize",{size:(file.size/1048576).toLocaleString(language,
    {minimumFractionDigits:1,maximumFractionDigits:1})});
const fileHeading=index=>(index+1)+". "+files[index].name;

function clearQueue(){
  files=[];
  file=null;
  selectedFile=0;
  processing=-1;
  arranging=null;
  previewPending=false;
  $("continuous").checked=false;
}
function resetTimings(){
  processing=-1;
  for(const item of files)Object.assign(item,{first:0,last:0,offset:0,duration:null});
}
function acceptSelection(msg){
  files=msg.files||[{name:msg.name,size:msg.size}];
  if(!multiple()||(!msg.add&&!arranging))$("continuous").checked=false;
  resetTimings();
  selectPreview(msg);
  chooseMode(false);
  const target=arranging?.target??selectedFile;
  const row=$("queue").children[target];
  row?.scrollIntoView({block:"nearest"});
  if(arranging&&row){
    const button=row.querySelector(arranging.action);
    (button?.disabled?row.querySelector("[data-preview]"):button)?.focus({preventScroll:true});
  }
  arranging=null;
}
function selectPreview(msg){
  selectedFile=msg.index??0;
  file={...files[selectedFile],source:msg.source};
  previewPending=false;
  setSource(msg.source);
}
function arrange(index,target,action){
  if(busy||arranging||index===target)return;
  const order=files.map((_,i)=>i);
  order.splice(index,1);
  if(target!==null)order.splice(target,0,index);
  confirmDiscard("replace",()=>{
    arranging={target:target??Math.min(index,order.length-1),action};
    send("arrange",{order});
  });
}
function dragFile(event,index){
  if(busy||event.button!==0||arranging)return;
  const grip=event.currentTarget, list=$("queue"), row=list.children[index];
  grip.setPointerCapture(event.pointerId);
  let target=index;
  row.classList.add("dragging");
  grip.onpointermove=e=>{
    const rect=list.getBoundingClientRect();
    if(e.clientY<rect.top+16)list.scrollTop-=10;
    if(e.clientY>rect.bottom-16)list.scrollTop+=10;
    const dest=document.elementFromPoint(e.clientX,e.clientY)?.closest(".fileRow");
    list.children[target].classList.remove("above","below");
    target=dest?Number(dest.dataset.index):index;
    if(target!==index)dest.classList.add(target<index?"above":"below");
  };
  grip.onlostpointercapture=grip.onpointerup=e=>{
    grip.onlostpointercapture=grip.onpointerup=grip.onpointermove=null;
    row.classList.remove("dragging");
    list.children[target].classList.remove("above","below");
    if(e.type==="pointerup")arrange(index,target,"[data-preview]");
  };
}
function updateQueueCount(){
  $("queueCount").textContent=processing>=0?t("fileProgress",{n:processing+1,total:files.length}):
    t(multiple()?"manyFiles":"oneFile",{n:files.length});
}
function focusFile(index){
  const list=$("queue"), old=list.querySelector(".active"), row=list.children[index];
  old?.classList.remove("active");
  old?.removeAttribute("aria-current");
  row.classList.add("active");
  row.setAttribute("aria-current","true");
  row.scrollIntoView({block:"nearest"});
}
function fileDetails(row,item){
  const detail=row.querySelector("small");
  detail.textContent=item.duration==null?fileSize(item):"✓ "+playerClock(item.duration)+
    (item.first===item.last?" · "+t("noSpeech"):"");
  detail.title=detail.textContent;
}
function drawQueue(){
  const multi=multiple(), list=$("queue");
  list.classList.toggle("locked",busy);
  $("filePanel").hidden=live||repeating;
  $("choose").hidden=live||repeating||multi;
  $("queueTools").hidden=!file;
  $("addFiles").disabled=busy;
  list.hidden=$("timing").hidden=$("exportHint").hidden=!multi;
  updateQueueCount();
  const hint=continuous()?"combinedExport":"separateExport";
  label("timingHint",hint);
  label("exportHint",hint);
  const rows=document.createDocumentFragment();
  if(multi)files.forEach((item,i)=>{
    const row=$("fileTemplate").content.firstElementChild.cloneNode(true);
    row.dataset.index=i;
    const active=(busy?processing:selectedFile)===i;
    row.classList.toggle("active",active);
    if(active)row.setAttribute("aria-current","true");
    const grip=row.querySelector(".grip");
    grip.title=t("dragFile");
    grip.onpointerdown=e=>dragFile(e,i);
    row.querySelector("strong").textContent=fileHeading(i);
    fileDetails(row,item);
    const button=(selector,key,click,disabled=false)=>{
      const el=row.querySelector(selector);
      el.disabled=busy||disabled;
      el.title=t(key)+" · "+item.name;
      el.setAttribute("aria-label",el.title);
      el.onclick=click;
    };
    button("[data-preview]","play",()=>preview(i,0,true));
    button("[data-move=up]","moveUp",()=>arrange(i,i-1,"[data-move=up]"),i===0);
    button("[data-move=down]","moveDown",()=>arrange(i,i+1,"[data-move=down]"),i===files.length-1);
    button("[data-remove]","removeFile",()=>arrange(i,null,"[data-remove]"));
    rows.append(row);
  });
  list.replaceChildren(rows);
}
$("addFiles").onclick=()=>send("choose",{add:true});
$("continuous").onchange=()=>{
  drawQueue();
  render();
  updatePlayer();
};

function startFile(index){
  processing=index;
  const item=files[index], prev=files[index-1];
  item.first=item.last=segments.length;
  item.wordsBefore=renderedWords;
  item.offset=prev?prev.offset+prev.duration:0;
  item.speakerOffset=prev?prev.speakerOffset+prev.speakers:0;
  updateQueueCount();
  focusFile(index);
}
function updateFile(rows){
  // Each partial is a new snapshot of just the current file.
  const item=files[processing];
  segments.length=item.first;
  for(const s of rows)segments.push({...s,fileIndex:processing});
  item.last=segments.length;
  savedText=!segments.length;
}
function endFile(index,duration){
  const item=files[index];
  item.duration=duration;
  item.speakers=segments.slice(item.first,item.last).reduce((max,s)=>Math.max(max,s.speaker||0),0);
  processing=-1;
  fileDetails($("queue").children[index],item);
}
function separateTranscripts(format){
  // Include completed silence, omit files never reached after a stop/error.
  return files.filter(item=>item.duration!=null||item.last>item.first)
    .map(item=>formatTranscript(format,segments.slice(item.first,item.last)));
}

// After a complete run the decoded durations give the player a global seek
// range. The audio decoder and all original word/segment times stay local.
const jointPlayer=()=>continuous()&&!busy&&files[files.length-1].duration!=null;
function playerDuration(){
  if(!jointPlayer())return playback?.duration;
  const last=files[files.length-1];
  return last.offset+last.duration;
}
function playerPosition(){
  return (playback?.position||0)+(jointPlayer()?files[selectedFile].offset:0);
}
function preview(index,from,play){
  if(busy||previewPending)return;
  if(index===selectedFile){
    if(play)listen(from);
    else send("seek",{seconds:from});
  }else{
    previewPending=true;
    send("preview",{index,from,play});
  }
}
function listenSegment(segment){
  preview(segment.fileIndex??0,segment.start,true);
}
function seekTo(seconds){
  if(!jointPlayer())return send("seek",{seconds});
  let index=files.length-1;
  while(index>0&&files[index].offset>seconds)index--;
  preview(index,seconds-files[index].offset,!!playback?.playing);
}
function restartPlayback(){
  if(jointPlayer())preview(0,0,true);
  else listen(0);
}
