"use strict";
const $ = id => document.getElementById(id);
const send = (cmd,extra={}) => window.ipc.postMessage(JSON.stringify({cmd,...extra}));
let live=true, busy=false, file=null, segments=[], started=0, stopping=false;
let usedSpeakers=false, notifyTimeout, lastRender=-1;
const pad=n=>String(n).padStart(2,"0");
function clock(seconds,millis=false) {
  const ms=Math.round(seconds*1000), s=Math.floor(ms/1000);
  return [Math.floor(s/3600),Math.floor(s/60)%60,s%60].map(pad).join(":")+
    (millis ? ","+String(ms%1000).padStart(3,"0"):"");
}
function toast(message){
  $("toast").textContent=message;
  $("toast").hidden=false;
  clearTimeout(notifyTimeout);
  notifyTimeout=setTimeout(()=>$("toast").hidden=true,3000);
}
function icon(name){return '<svg><use href="#'+name+'"/></svg>'}
function controls(){
  $("recorder").hidden=!live;
  $("choose").hidden=live;
  $("live").setAttribute("aria-pressed",String(live));
  $("import").setAttribute("aria-pressed",String(!live));
  for (const id of ["live","import","choose","device","speakers"]) $(id).disabled=busy;
  $("start").disabled=stopping || (!live&&!file);
  $("start").classList.toggle("stop",busy);
  const title=stopping ? "Finishing…" : busy ? (live ? "Stop recording":"Cancel") : (live ? "Start recording":"Transcribe file");
  $("start").innerHTML=icon(busy ? "stop":live ? "mic":"file")+"<span>"+title+"</span>";
  $("filename").textContent=file ? file.name : "Choose an audio file";
  $("fileinfo").textContent=file ? (file.size/1048576).toFixed(1)+" MB · Click to change" : "or drop a file here";
  $("formats").hidden=!!file;
  $("choose").querySelector("use").setAttribute("href",file?"#file":"#upload");
  $("speakerhint").textContent=busy?"Set before starting a session":segments.length&&!usedSpeakers?"Enable for the next transcription":"Separate speakers with Nemotron 3";
  $("clear").disabled=!segments.length||busy;
  $("copyText").disabled=$("export").disabled=!segments.length;
}
function chooseMode(isLive){
  if(busy)return;
  live=isLive;
  $("error").hidden=true;
  controls();
  if(!segments.length) resetEmpty();
}
function resetEmpty(){
  $("emptytitle").textContent="Ready to transcribe";
  $("emptyinfo").textContent=live?"Start recording or open an audio file to see your Northern Sámi transcript here.":
    file?"Select Transcribe file to begin.":"Choose an audio file or drop it anywhere in this window.";
}
function confirmDiscard(label,then){
  if(!segments.length)return then();
  $("confirmtitle").textContent=label==="Clear"?"Clear transcript?":"Replace the current transcript?";
  $("replace").textContent=label;
  $("confirm").returnValue="cancel";
  $("confirm").onclose=()=>{if($("confirm").returnValue==="ok")then()};
  $("confirm").showModal();
}
function render(follow=false){
  const area=$("text");
  const bottom=area.scrollHeight-area.scrollTop-area.clientHeight<60;
  const showTimes=$("timestamps").checked, showSpeakers=$("speakers").checked;
  const fragment=document.createDocumentFragment();
  let total=0;
  for(const s of segments){
    const row=document.createElement("div");
    if(s.partial)row.className="partial";
    const meta=document.createElement("div");
    meta.className="meta";
    if(showTimes){
      const time=document.createElement("time");
      time.textContent=clock(s.start);
      time.title=clock(s.start,true)+" – "+clock(s.end,true);
      meta.append(time);
    }
    if(showSpeakers&&s.speaker){
      const badge=document.createElement("b");
      badge.dataset.n=s.speaker;
      badge.textContent="Speaker "+s.speaker;
      meta.append(badge);
    }
    if(meta.childElementCount) row.append(meta);
    const line=document.createElement("p");
    line.textContent=s.text;
    total+=s.text.trim().split(/\s+/).filter(Boolean).length;
    row.append(line);
    fragment.append(row);
  }
  area.replaceChildren(fragment);
  area.hidden=!segments.length;
  $("empty").hidden=!!segments.length;
  if(follow&&bottom)area.scrollTop=area.scrollHeight;
  $("count").textContent=total+(total===1?" word":" words");
  $("clear").disabled=!segments.length||busy;
  $("copyText").disabled=$("export").disabled=!segments.length;
}
function formatTranscript(format){
  const label=s=>$("speakers").checked&&s.speaker?"Speaker "+s.speaker+": ":"";
  if(format==="json")return JSON.stringify(segments.map(s=>({
    start:+s.start.toFixed(3),end:+s.end.toFixed(3),...($("speakers").checked&&s.speaker?{speaker:s.speaker}:{}),text:s.text,partial:s.partial
  })),null,2);
  if(format==="srt")return segments.map((s,i)=>[i+1,clock(s.start,true)+" --> "+clock(Math.max(s.end,s.start+.08),true),label(s)+s.text].join("\n")).join("\n\n")+"\n";
  return segments.map(s=>($("timestamps").checked?"["+clock(s.start)+"] ":"")+label(s)+s.text).join("\n");
}
function menu(open){
  $("menu").hidden=!open;
  $("export").setAttribute("aria-expanded",String(open));
}
function begin(){
  busy=true;
  stopping=false;
  usedSpeakers=$("speakers").checked;
  $("error").hidden=true;
  $("timer").textContent="00:00:00";
  $("status").textContent="Loading models…";
  $("emptytitle").textContent=live?"Preparing microphone…":"Transcribing audio…";
  $("emptyinfo").textContent="Processing on this device.";
  $("state").textContent="Starting";
  $("progress").hidden=live;
  $("progress").removeAttribute("value");
  segments=[];
  lastRender=-1;
  controls();
  render();
  send("start",{live,speakers:usedSpeakers,device:$("device").value});
}
function finish(message){
  const cancelled=stopping&&!live;
  busy=false;
  started=0;
  stopping=false;
  $("meter").hidden=$("progress").hidden=true;
  $("recorder").classList.remove("recording");
  $("status").textContent=message?"Recording stopped":live?"Recording ended":"Ready to record";
  $("state").textContent=message?"Stopped":cancelled?"Cancelled":"Complete";
  controls();
  if(message){
    $("error").textContent=message;
    $("error").hidden=false;
  }
  if(!segments.length){
    resetEmpty();
    if(!message&&!cancelled){
      $("emptytitle").textContent="No speech detected";
      $("emptyinfo").textContent=live?"Check your microphone and try again.":"Try a different audio file.";
    }
  }
}
const bars=Array.from({length:39},()=>{const el=document.createElement("i");$("meter").append(el);return el});
const peaks=bars.map(()=>0);
window.receive=msg=>{
  switch(msg.event){
    case "devices":{
      const current=$("device").value;
      $("device").replaceChildren(new Option("System microphone",""),...msg.names.map(n=>new Option(n,n)));
      if(msg.names.includes(current))$("device").value=current;
      break;
    }
    case "about":$("notice").textContent=msg.notice;break;
    case "file":file=msg;chooseMode(false);break;
    case "drag":$("drag").hidden=busy||!msg.over;break;
    case "listening":
      if(stopping)break;
      $("recorder").classList.add("recording");
      started=performance.now();
      $("status").textContent="Recording";
      $("emptytitle").textContent="Listening…";
      $("emptyinfo").textContent="Your words will appear here as you speak.";
      $("state").textContent="Live";
      peaks.fill(0);
      $("meter").hidden=false;
      break;
    case "meter":
      peaks.shift();
      peaks.push(Math.min(1,Math.sqrt(msg.peak)*1.6));
      bars.forEach((b,i)=>b.style.height=(3+37*peaks[i])+"px");
      break;
    case "progress":
      if(stopping)break;
      if(msg.total)$("progress").value=Math.min(msg.pos/msg.total,1);
      $("fileinfo").textContent=clock(msg.pos)+(msg.total?" / "+clock(msg.total):"");
      $("state").textContent="Transcribing";
      break;
    case "text":
      segments=msg.segments;
      render(true);
      break;
    case "done":finish();break;
    case "error":finish(msg.message);break;
    case "toast":toast(msg.message);break;
  }
};
$("live").onclick=()=>{chooseMode(true);send("devices")};
$("import").onclick=()=>chooseMode(false);
$("choose").onclick=()=>send("choose");
$("timestamps").onchange=()=>render();
$("speakers").onchange=()=>{render();controls()};
$("start").onclick=()=>{
  if(!busy)return confirmDiscard("Replace",begin);
  stopping=true;
  started=0;
  $("status").textContent="Finishing…";
  $("state").textContent=live?"Finishing":"Cancelling";
  $("meter").hidden=true;
  controls();
  send("stop");
};
$("copyText").onclick=()=>send("copy",{text:formatTranscript("txt")});
$("export").onclick=e=>{e.stopPropagation();menu($("menu").hidden)};
$("menu").onclick=e=>{
  const format=e.target.dataset.format;
  if(format)send("save",{text:formatTranscript(format),format});
};
document.addEventListener("click",()=>menu(false));
document.addEventListener("keydown",e=>{if(e.key==="Escape")menu(false)});
$("clear").onclick=()=>confirmDiscard("Clear",()=>{
  segments=[];
  $("error").hidden=true;
  $("timer").textContent="00:00:00";
  $("status").textContent="Ready to record";
  $("state").textContent="";
  controls();render();resetEmpty();
});
$("about").onclick=()=>$("credits").showModal();
setInterval(()=>{
  if(!started)return;
  const seconds=Math.floor((performance.now()-started)/1000);
  if(seconds!==lastRender){$("timer").textContent=clock(seconds);lastRender=seconds}
},200);
controls();
send("ready");
