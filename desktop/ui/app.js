"use strict";
const $ = id => document.getElementById(id);
const send = (cmd,extra={}) => window.ipc.postMessage(JSON.stringify({cmd,...extra}));
let live=true, busy=false, file=null, segments=[], stopping=false;
let repeating=false, usedSpeakers=false, notifyTimeout;
let micState="idle", continuation=null;
let language=document.documentElement.lang;
function t(key, values={}){
  const text=catalog[language][key] ?? catalog.en[key] ?? "";
  return text.replace(/\{(\w+)\}/g, (_,name)=>values[name]);
}
// Keep the key of each dynamic message so switching language during recording
// preserves the current phase, progress, selected input and transcript.
function label(id,key){
  const el=$(id);
  el.dataset.i18n=key;
  el.textContent=t(key);
}
function localize(code){
  language=Object.prototype.hasOwnProperty.call(catalog,code)?code:"en";
  document.documentElement.lang=$("language").value=language;
  document.querySelectorAll("[data-i18n]").forEach(el=>el.textContent=t(el.dataset.i18n));
  document.querySelectorAll("[data-aria]").forEach(el=>el.setAttribute("aria-label",t(el.dataset.aria)));
  document.querySelectorAll("[data-title]").forEach(el=>el.title=t(el.dataset.title));
  $("device").options[0].text=t("systemMic");
  controls();
  render();
}
$("language").onchange=()=>{
  localize($("language").value);
  send("setLanguage",{language});
};
const pad=n=>String(n).padStart(2,"0");
function clock(seconds,millis=false) {
  const ms=Math.round(seconds*1000), s=Math.floor(ms/1000);
  return [Math.floor(s/3600),Math.floor(s/60)%60,s%60].map(pad).join(":")+
    (millis ? ","+String(ms%1000).padStart(3,"0"):"");
}
function toast(key,values){
  if(values){
    delete $("toast").dataset.i18n;
    $("toast").textContent=t(key,values);
  }else label("toast",key);
  $("toast").hidden=false;
  clearTimeout(notifyTimeout);
  notifyTimeout=setTimeout(()=>$("toast").hidden=true,3000);
}
// The native player owns audio. Track only the active source and its clock here.
// Metadata can arrive just before the file/recording notification.
let source=null, playback=null, pendingClock=null, current=-1, scrubbing=false;
const playerClock=seconds=>clock(seconds).replace(/^00:/,"");
function setSource(id){
  source=id;
  playback=id && pendingClock?.source===id ? pendingClock : null;
  pendingClock=null;
  scrubbing=false;
  updatePlayer();
}
function updatePlayer(){
  $("player").hidden=busy||!source;
  const key=playback?.playing?"pause":"play";
  $("togglePlay").querySelector("use").setAttribute("href","#"+key+"Icon");
  $("togglePlay").title=t(key);
  $("togglePlay").querySelector("span").textContent=t(key);
  const duration=playerDuration();
  $("duration").textContent=duration>0?playerClock(duration):"--:--";
  if(!busy&&recording()&&duration>0)$("timer").textContent=clock(duration);
  $("seek").disabled=!(duration>0);
  $("seek").max=duration || 1;
  if(!scrubbing){
    const pos=playerPosition();
    $("elapsed").textContent=playerClock(pos);
    $("seek").value=pos;
    $("seek").setAttribute("aria-valuetext",playerClock(pos));
    highlight(playback?.position||0);
  }
}
function highlight(pos){
  let index=-1;
  if(!busy && source && playback?.playing && !playback.ended){
    const {first=0,last=segments.length}=multiple()?files[selectedFile]:{};
    let low=first, high=last;
    while(low<high){
      const mid=(low+high)>>>1;
      if(segments[mid].start<=pos)low=mid+1;
      else high=mid;
    }
    if(low>first && pos<segments[low-1].end)index=low-1;
  }
  if(index===current)return;
  const area=$("text");
  const old=area.children[current];
  if(old){old.classList.remove("current");old.removeAttribute("aria-current")}
  current=index;
  if(index<0)return;
  const row=area.children[index];
  row.classList.add("current");
  row.setAttribute("aria-current","true");
  const target=row.getBoundingClientRect(), view=area.getBoundingClientRect();
  if(follow && $("findBar").hidden && (target.top<view.top || target.bottom>view.bottom))
    row.scrollIntoView({block:"center",behavior:"instant"});
}
function listen(from){
  if(!source || busy)return;
  if(from==null&&playback?.ended&&jointPlayer())return restartPlayback();
  send("play",{from:from??(playback?.ended?0:null)});
}
$("togglePlay").onclick=()=>playback?.playing?send("pause"):listen();
$("restart").onclick=()=>restartPlayback();
$("seek").oninput=()=>{
  scrubbing=true;
  const value=playerClock(+$("seek").value);
  $("elapsed").textContent=value;
  $("seek").setAttribute("aria-valuetext",value);
};
$("seek").onchange=()=>{
  scrubbing=false;
  seekTo(+$("seek").value);
};
$("seek").onpointercancel=()=>{scrubbing=false;updatePlayer()};
function makeJump(row,s){
  row.tabIndex=0;
  row.classList.add("jump");
  row.setAttribute("role","button");
  row.title=t("playFrom",{time:clock(displayTime(s))});
  row.onclick=()=>{if(!window.getSelection()?.toString())listenSegment(s)};
  row.onkeydown=e=>{
    if(e.key==="Enter"||e.key===" "){
      e.preventDefault();
      if(!e.repeat)listenSegment(s);
    }
  };
}
function controls(){
  updatePlayer();
  $("recorder").hidden=!live&&!repeating;
  drawQueue();
  $("live").setAttribute("aria-pressed",String(live||repeating));
  $("import").setAttribute("aria-pressed",String(!live&&!repeating));
  for (const id of ["live","import","choose","device","speakers"]) $(id).disabled=busy;
  $("start").disabled=stopping || (!live&&!file&&!busy);
  $("start").classList.toggle("stop",busy);
  const paused=micState==="paused"||micState==="resuming";
  const pause=$("pauseRecording");
  pause.hidden=!busy||!live||stopping;
  pause.disabled=!["listening","paused"].includes(micState);
  pause.classList.toggle("resume",paused);
  pause.querySelector("use").setAttribute("href",paused?"#playIcon":"#pauseIcon");
  pause.querySelector("span").textContent=t(paused?"resume":"pause");
  pause.setAttribute("aria-label",t(paused?"resumeRecording":"pauseRecording"));
  const title=stopping ? "finishing" : busy ? (live ? "stopShort":"cancel") : (live ? "start":multiple()?"transcribeAll":"transcribeFile");
  $("start").querySelector("use").setAttribute("href",busy ? "#stop":live ? "#mic":"#file");
  $("start").querySelector("span").textContent=t(title);
  $("filename").textContent=file ? file.name : t("chooseFile");
  if(!file || !busy || live || !$("progress").hasAttribute("value")){
    $("fileinfo").textContent=file?fileSize(file):t("dropHere");
  }
  $("formats").hidden=!!file;
  $("change").hidden=!file||busy;
  $("choose").classList.toggle("selected",!!file);
  $("choose").title=file?file.name:"";
  $("choose").querySelector("use").setAttribute("href",file?"#file":"#upload");
  label("speakerhint",busy?"speakerBusy":segments.length&&!usedSpeakers?"speakerNext":"speakerHint");
  exportControls();
}
function exportControls(){
  const audio=recording();
  $("clear").disabled=(!segments.length&&!audio)||busy;
  $("copyText").disabled=!segments.length;
  $("export").disabled=(!segments.length&&!audio)||busy;
  $("exportAudio").hidden=!audio||busy;
  for(const button of $("menu").querySelectorAll('button:not([data-format="wav"])')){
    button.disabled=busy||!segments.length;
  }
}
function chooseMode(isLive){
  if(busy)return;
  live=isLive;
  $("error").hidden=true;
  controls();
  if(!segments.length) resetEmpty();
}
function resetEmpty(){
  label("emptytitle","ready");
  label("emptyinfo",live?"emptyMic":multiple()?"emptyQueue":file?"emptySelected":"emptyFile");
}
let renderedWords=0;
function render(follow=false){
  hideScore();
  const area=$("text");
  const bottom=area.scrollHeight-area.scrollTop-area.clientHeight<60;
  const showTimes=$("timestamps").checked, showSpeakers=$("speakers").checked;
  const fragment=document.createDocumentFragment();
  // A new partial can only revise the current file. Leave earlier transcript
  // rows in place until the user changes a display option or the job ends.
  const snapshot=follow&&processing>=0?files[processing]:null;
  const first=snapshot?.first??0;
  let total=snapshot?.wordsBefore??0;
  for(let i=first;i<segments.length;i++){
    const s=segments[i];
    const row=document.createElement("div");
    if(s.partial)row.className="partial";
    if(multiple()&&i===files[s.fileIndex].first){
      const heading=document.createElement("div");
      heading.className="fileHeading";
      heading.textContent=fileHeading(s.fileIndex);
      row.append(heading);
    }
    const meta=document.createElement("div");
    meta.className="meta";
    if(showTimes){
      const time=document.createElement("time");
      time.textContent=clock(displayTime(s));
      time.title=clock(displayTime(s),true)+" – "+clock(displayTime(s,"end"),true);
      meta.append(time);
      if(source&&!busy)makeJump(row,s);
    }
    if(showSpeakers&&s.speaker){
      const badge=document.createElement("b");
      badge.dataset.n=displaySpeaker(s);
      badge.textContent=t("speaker",{n:displaySpeaker(s)});
      meta.append(badge);
    }
    if(meta.childElementCount) row.append(meta);
    const line=document.createElement("p");
    line.lang="se";
    if($("findBar").hidden)drawWords(line,s);
    total+=s.text.trim().split(/\s+/).filter(Boolean).length;
    row.append(line);
    fragment.append(row);
  }
  current=-1;
  renderedWords=total;
  if(first){
    while(area.childElementCount>first)area.lastElementChild.remove();
    area.append(fragment);
  }else area.replaceChildren(fragment);
  if(!$("findBar").hidden) search(false);
  area.hidden=!segments.length;
  $("empty").hidden=!!segments.length;
  if(follow&&bottom)area.scrollTop=area.scrollHeight;
  highlight(playback?.position||0);
  $("count").textContent=t(total===1?"word":"words",{n:total});
  exportControls();
}
function formatTranscript(format,rows=segments){
  const includeNames=multiple()&&rows===segments;
  if(continuous())rows=rows.map(s=>({...s,start:displayTime(s),end:displayTime(s,"end"),speaker:displaySpeaker(s)}));
  const label=s=>$("speakers").checked&&s.speaker?t("speaker",{n:s.speaker})+": ":"";
  if(format==="json")return JSON.stringify(rows.map(s=>({
    start:+s.start.toFixed(3),end:+s.end.toFixed(3),...($("speakers").checked&&s.speaker?{speaker:s.speaker}:{}),text:s.text,partial:s.partial
  })),null,2);
  if(format==="srt"||format==="vtt"){
    const vtt=format==="vtt";
    const stamp=seconds=>clock(seconds,true).replace(",",vtt?".":",");
    const cues=rows.map((s,i)=>{
      const timing=stamp(s.start)+" --> "+stamp(Math.max(s.end,s.start+.08));
      let text=(label(s)+s.text).replace(/\s*\r?\n\s*/g," ").trim();
      if(vtt)text=text.replace(/&/g,"&amp;").replace(/</g,"&lt;").replace(/>/g,"&gt;");
      return (vtt?"":(i+1)+"\n")+timing+"\n"+text;
    });
    return (vtt?"WEBVTT\n\n":"")+cues.join("\n\n")+"\n";
  }
  return rows.map((s,i)=>{
    const heading=includeNames&&s.fileIndex!==rows[i-1]?.fileIndex?
      (i?"\n":"")+fileHeading(s.fileIndex)+"\n":"";
    return heading+($("timestamps").checked?"["+clock(s.start)+"] ":"")+label(s)+s.text;
  }).join("\n");
}
function menu(open){
  $("menu").hidden=!open;
  $("export").setAttribute("aria-expanded",String(open));
}
function startLive(append=false){
  if(busy||saving||(append&&!recording()))return;
  chooseMode(true);
  begin(false,append);
}
function requestRecording(){
  confirmDiscard("record",()=>startLive());
}
function begin(repeat=false,append=false){
  closeFind();
  repeating=repeat;
  if(repeat)live=false;
  busy=true;
  micState=live?"starting":"idle";
  // A take is tentative until native capture returns a combined source. Keep
  // both the previous transcript and its save state on a failed or empty take.
  continuation=append?{
    segments,usedSpeakers,savedText,
    speakerOffset:segments.reduce((n,s)=>Math.max(n,s.speaker||0),0),
    labels:$("speakers").checked
  }:null;
  resetTimings();
  if(live&&!append){clearQueue();savedAudio=true;setSource(null)}
  else if(playback)playback={...playback,playing:false,position:0,ended:false};
  stopping=false;
  usedSpeakers=diarize||(append&&usedSpeakers);
  if(!append||!continuation.usedSpeakers)$("speakers").checked=diarize;
  if(!append){savedText=true;segments=[];}
  $("error").hidden=true;
  $("timer").textContent=clock(append?playback?.duration||0:0);
  label("status","loading");
  label("emptytitle",live?"preparing":"processingFile");
  label("emptyinfo","processing");
  label("state","starting");
  $("progress").hidden=live||repeating;
  $("progress").removeAttribute("value");
  controls();
  render();
  send("start",{live,repeat,append,speakers:diarize,device:$("device").value});
}
function finish(message,completedTake=false){
  if(continuation&&!completedTake){
    ({segments,usedSpeakers,savedText}=continuation);
    $("speakers").checked=continuation.labels;
  }
  continuation=null;
  const cancelled=stopping&&!live;
  if(repeating){live=true;repeating=false;}
  processing=-1;
  busy=false;
  micState="idle";
  stopping=false;
  $("meter").hidden=$("progress").hidden=true;
  $("recorder").classList.remove("recording","paused");
  label("status",message?"recordingStopped":live?"recordingEnded":"readyRecord");
  label("state",message?"stopped":cancelled?"cancelled":"complete");
  controls();render();
  if(multiple()&&selectedFile!==0&&!message&&!cancelled)preview(0,0,false);
  if(message){
    label("errorMessage",message.key);
    $("detail").textContent=message.detail||"";
    $("diagnostic").hidden=!message.detail;
    $("diagnostic").open=false;
    $("error").hidden=false;
  }
  if(!segments.length){
    resetEmpty();
    if(!message&&!cancelled){
      label("emptytitle","noSpeech");
      label("emptyinfo",live?"retryMic":"retryFile");
    }
  }
}
const bars=Array.from({length:39},()=>{const el=document.createElement("i");$("meter").append(el);return el});
const peaks=bars.map(()=>0);
function receiveEvent(msg){
  switch(msg.event){
    case "command": command(msg.id);break;
    case "preferences":preferences(msg);break;
    case "updates":updateResult(msg.result);break;
    case "saveResult":saved(msg);break;
    case "devices":{
      const current=inputOverride??prefs?.device??"";
      $("device").replaceChildren(new Option(t("systemMic"),""),...msg.names.map(n=>new Option(n,n)));
      if(msg.names.includes(current))$("device").value=current;
      break;
    }
    case "about":$("notice").textContent=msg.notice;break;
    case "offerFile":{
      if(busy||document.querySelector("dialog[open]"))send("acceptFile",{accept:false});
      else confirmDiscard("replace",()=>send("acceptFile",{accept:true}),()=>send("acceptFile",{accept:false}));
      break;
    }
    case "file":
      closeFind();
      savedText=savedAudio=true;
      segments=[];
      label("state","");
      acceptSelection(msg);
      render();
      break;
    case "preview":
      selectPreview(msg);
      focusFile(selectedFile);
      break;
    case "fileStart":startFile(msg.index);break;
    case "fileEnd":endFile(msg.index,msg.duration);break;
    case "playback":
      if(msg.source!==source){
        if(!pendingClock||msg.source>=pendingClock.source)pendingClock=msg;
        break;
      }
      if(playback?.playing&&msg.ended&&!msg.error&&jointPlayer()&&selectedFile+1<files.length)
        preview(selectedFile+1,0,true);
      playback=msg;
      updatePlayer();
      if(msg.error)toast("playbackError");
      break;
    case "drag":$("drag").hidden=busy||!msg.over;break;
    case "listening":
      if(stopping)break;
      $("timer").textContent=clock(msg.offset||0);
      // Fall through to the same controls used after a successful resume.
    case "recordingPaused":{
      if(stopping||!busy||!live)break;
      const paused=!!msg.paused;
      micState=paused?"paused":"listening";
      $("recorder").classList.toggle("recording",!paused);
      $("recorder").classList.toggle("paused",paused);
      label("status",paused?"recordingPaused":"recording");
      label("emptytitle",paused?"recordingPaused":"listening");
      label("emptyinfo",paused?"pausedHint":"asYouSpeak");
      label("state",paused?"recordingPaused":"live");
      peaks.fill(0);
      $("meter").hidden=paused;
      controls();
      break;
    }
    case "resumeFailed":
      stopping=true;
      label("status","finishing");
      label("state","finishing");
      label("errorMessage","resumeError");
      $("diagnostic").hidden=true;
      $("error").hidden=false;
      controls();
      break;
    case "meter":
      if(stopping||!["listening","pausing"].includes(micState))break;
      if(Number.isFinite(msg.elapsed))$("timer").textContent=clock(msg.elapsed);
      peaks.shift();
      peaks.push(Math.min(1,Math.sqrt(msg.peak)*1.6));
      bars.forEach((b,i)=>b.style.height=(3+37*peaks[i])+"px");
      break;
    case "progress":
      if(stopping)break;
      if(msg.total)$("progress").value=Math.min(msg.pos/msg.total,1);
      $("fileinfo").textContent=clock(msg.pos)+(msg.total?" / "+clock(msg.total):"");
      if(processing>=0)$("queue").children[processing].querySelector("small").textContent=
        playerClock(msg.pos)+(msg.total?" / "+playerClock(msg.total):"");
      label("state","transcribing");
      break;
    case "text":
      if(processing>=0)updateFile(msg.segments);
      else if(continuation){
        // Each live update replaces just this take's provisional words.
        // Speaker numbers are local to each recognizer.
        const {speakerOffset}=continuation;
        segments=continuation.segments.concat(msg.segments.map(s=>
          s.speaker?{...s,speaker:s.speaker+speakerOffset}:s));
        savedText=continuation.savedText&&!msg.segments.length;
      }else{
        savedText=!msg.segments.length;
        segments=msg.segments;
      }
      render(true);
      break;
    case "done":
      if(msg.source){savedAudio=false;setSource(msg.source);}
      finish(null,!!msg.source);
      if(deferredClose){const id=deferredClose;deferredClose=null;requestClose(id);}
      break;
    case "error":deferredClose=null;finish(msg);break;
    case "toast":
      if(msg.command==="arrange")arranging=null;
      if(msg.command==="preview")previewPending=false;
      toast(msg.key);
      break;
  }
};
// An explicit system-default selection also wins over a late device list.
let inputOverride=null;
$("device").onchange=()=>{inputOverride=$("device").value};
$("live").onclick=()=>{chooseMode(true);send("devices")};
$("import").onclick=()=>chooseMode(false);
$("choose").onclick=()=>send("choose");
$("timestamps").onchange=()=>render();
$("confidence").onchange=()=>{
  refreshConfidence();
  if(prefs)send("applySettings",{prefs:{...prefs,confidence:$("confidence").checked},language});
};
$("speakers").onchange=()=>{
  if(!segments.length||!usedSpeakers) diarize=$("speakers").checked;
  render();controls();
};
$("pauseRecording").onclick=()=>{
  if(!busy||!live||stopping||$("pauseRecording").disabled)return;
  const paused=micState==="listening";
  micState=paused?"pausing":"resuming";
  label("status",micState);
  controls();
  send("pauseRecording",{paused});
};
$("start").onclick=()=>{
  if(!busy)return live?requestRecording():confirmDiscard("replace",()=>begin());
  stopping=true;
  label("status","finishing");
  label("state",live?"finishing":"cancelling");
  $("meter").hidden=true;
  controls();
  send("stop");
};
$("copyText").onclick=()=>send("copy",{text:formatTranscript("txt")});
$("export").onclick=e=>{e.stopPropagation();menu($("menu").hidden)};
$("menu").onclick=e=>{
  const format=e.target.closest("button")?.dataset.format;
  if(format)save(format);
};
document.addEventListener("click",()=>menu(false));
document.addEventListener("keydown",e=>{if(e.key==="Escape")menu(false)});
$("clear").onclick=()=>confirmDiscard("clear",()=>{
  closeFind();
  savedText=savedAudio=true;
  send("clear");
  resetTimings();
  setSource(file?.source??null);
  segments=[];
  $("speakers").checked=diarize;
  $("error").hidden=true;
  $("timer").textContent="00:00:00";
  label("status","readyRecord");
  label("state","");
  controls();render();resetEmpty();
});
$("about").onclick=()=>$("credits").showModal();
