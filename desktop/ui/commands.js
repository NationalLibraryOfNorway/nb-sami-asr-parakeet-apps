// Document commands are shared by the toolbar, keyboard and native menus.
const speeds=[0.5,0.75,1,1.25,1.5,2];
const formats=["txt","srt","vtt","json"];
let platform="", version="", recent=[], prefs=null, follow=true, diarize=false;
let speed=1, zoom=1, full=false, savedText=true, savedAudio=true, saving=null;
let deferredClose=null, lastMenu="", checking=false;
const recording=()=>Boolean(source&&!file);
const isMac=()=>platform==="macos";
const speedLabel=n=>n+"×";
const fileLabel=f=>({txt:t("plain"),vtt:"WebVTT",srt:t("subtitles"),json:t("segments")})[f]+" (."+f+")";
for(const value of speeds)$("rate").add(new Option(speedLabel(value),value));
$("rate").value=speed;
$("rate").onchange=()=>setSpeed(Number($("rate").value));
function setSpeed(value){
  if(!speeds.includes(value))return;
  speed=value;
  $("rate").value=value;
  send("speed",{speed});
}
function preferences(message){
  const old=prefs;
  ({platform,version,prefs,recent}=message);
  if(language!==message.language)localize(message.language);
  if(!old||old.follow!==prefs.follow)follow=prefs.follow;
  if(!old||old.speed!==prefs.speed)setSpeed(prefs.speed);
  if(!busy&&(!old||old.device!==prefs.device)){
    inputOverride=null;
    $("device").value=prefs.device;
    if($("device").selectedIndex<0)$("device").value="";
  }
  if(!busy&&(!old||old.speakers!==prefs.speakers)){
    diarize=prefs.speakers;
    if(!segments.length&&!busy)$("speakers").checked=diarize;
  }
  if(!old||old.timestamps!==prefs.timestamps){
    if(!segments.length&&!busy)$("timestamps").checked=prefs.timestamps;
  }
  if($("confidence").checked!==!!prefs.confidence){
    $("confidence").checked=!!prefs.confidence;
    refreshConfidence();
  }
  $("credits").querySelector("h2").textContent=t("about")+" · "+version;
  $("query").placeholder=t("find");
  controls();
}
function resetSession(){
  send("reset");
  clearQueue();
  savedText=savedAudio=true;
  segments=[];
  usedSpeakers=false;
  closeFind();
  setSource(null);
  $("timestamps").checked=prefs?.timestamps??true;
  $("speakers").checked=diarize=prefs?.speakers??false;
  inputOverride=null;
  $("device").value=prefs?.device||"";
  if($("device").selectedIndex<0)$("device").value="";
  $("timer").textContent="00:00:00";
  label("state","");
  label("status","readyRecord");
  chooseMode(true);
  render();
}
function save(format,then=()=>{},cancel=()=>{}){
  if(saving){toast("working");cancel();return}
  if(platform)saving={format,then,cancel};
  if(format==="wav")send("saveRecording");
  else if(multiple()&&!continuous())send("saveBatch",{format,parts:separateTranscripts(format)});
  else send("save",{text:formatTranscript(format),format});
  syncMenus();
}
function saved(msg){
  if(!saving)return;
  const {format,then,cancel}=saving;
  saving=null;
  if(msg.status==="saved"){
    if(format==="wav")savedAudio=true;
    else if(!busy)savedText=true;
    if(msg.folder)toast("batchSaved",{folder:msg.folder});
    else toast("saved");
    then();
  }else{
    cancel();
    if(msg.status==="error")toast("saveError");
  }
}
function confirmDiscard(action,then,cancel=()=>{},keepRecording=false){
  if(saving){toast("working");cancel();return}
  const text=!savedText&&segments.length>0;
  const audio=!savedAudio&&recording()&&!keepRecording;
  const closing=action==="close"||action==="quit";
  if(!text&&!audio&&(closing||(!segments.length&&!recording())))return then();
  const dialog=$("confirm");
  if(dialog.open){cancel();return}
  const canAppend=action==="record"&&recording();
  dialog.classList.toggle("continuation",canAppend);
  $("append").hidden=!canAppend;
  $("protect").classList.toggle("primary",!canAppend);
  label("confirmtitle",canAppend?"continueQuestion":closing?"saveBefore":action==="clear"?"clearQuestion":"replaceQuestion");
  const warnings=[text&&t("loseText"),audio&&t("loseAudio")].filter(Boolean);
  dialog.querySelector("p").textContent=canAppend?t(warnings.length?"continueHint":"continueSavedHint"):warnings.join(" ");
  dialog.querySelector("p").hidden=!canAppend&&!warnings.length;
  label("replace",closing?"discardNow":action==="record"?"replace":action);
  $("protect").hidden=!warnings.length;
  label("protect",canAppend?"saveAndReplace":audio&&!text?"saveRecording":"saveNow");
  dialog.returnValue="cancel";
  dialog.onclose=()=>{
    if(dialog.returnValue==="append"&&canAppend)startLive(true);
    else if(dialog.returnValue==="ok")then();
    else if(dialog.returnValue==="save"){
      const saveAudio=()=>audio?save("wav",then,cancel):then();
      if(text)save(prefs?.format||"txt",saveAudio,cancel);
      else saveAudio();
    }else cancel();
    syncMenus();
  };
  dialog.showModal();
  syncMenus();
}
function requestClose(id){
  if(saving){toast("working");return}
  if($("confirm").open)return;
  if(busy){
    if(stopping){deferredClose=id;return}
    const dialog=$("confirm");
    dialog.classList.remove("continuation");
    $("append").hidden=true;
    label("confirmtitle","finishFirst");
    dialog.querySelector("p").hidden=true;
    $("protect").hidden=true;
    label("replace","stopFirst");
    dialog.returnValue="cancel";
    dialog.onclose=()=>{
      if(dialog.returnValue==="ok"){
        if(busy){deferredClose=id;$("start").click();}
        else requestClose(id);
      }
      syncMenus();
    };
    dialog.showModal();
    return;
  }
  confirmDiscard(id,()=>{
    resetSession();
    send("finishClose",{quit:id==="quit"});
  });
}

// Highlight text nodes only. Never interpolate transcribed speech into markup.
let hits=[], match=-1;
function closeFind(){
  if($("findBar").hidden)return;
  $("query").value="";
  search(false);
  $("findBar").hidden=true;
}
// Use the seven cubic bands from whisper.cpp's CLI (examples/cli/cli.cpp).
// Darker ink keeps the words legible on white and on the active segment.
const scoreColors=["#b42332","#b63a14","#a84706","#945900","#806400","#58730e","#08734b"];
const scoreBand=p=>Math.min(6,Math.floor(7*p*p*p));
for(const color of scoreColors){
  const swatch=document.createElement("i");
  swatch.style.backgroundColor=color;
  $("scoreScale").append(swatch);
}
function refreshConfidence(){
  $("scoreHint").hidden=$("confidence").checked;
  $("scoreLegend").hidden=!$("confidence").checked;
  search(false);
}
const scoreTip=$("scoreTip");
function hideScore(){scoreTip.hidden=true}
$("text").addEventListener("pointerover",e=>{
  const word=e.target.closest(".scored");
  if(!word||e.buttons||e.pointerType==="touch")return;
  scoreTip.querySelector("b").textContent=word.dataset.confidence;
  scoreTip.querySelector(".raw").textContent="("+word.dataset.score+")";
  scoreTip.hidden=false;
  // Anchor to the hovered line even for a compound that wraps mid-word.
  const rect=Array.from(word.getClientRects()).find(r=>r.top<=e.clientY&&r.bottom>=e.clientY)
    ||word.getBoundingClientRect();
  const x=(rect.left+rect.right-scoreTip.offsetWidth)/2;
  const above=rect.top-scoreTip.offsetHeight-7, below=rect.bottom+7;
  const lastLine=word.parentElement.getBoundingClientRect().bottom-rect.bottom<10;
  const fitsBelow=below+scoreTip.offsetHeight<=innerHeight-6;
  scoreTip.style.left=Math.max(6,Math.min(x,innerWidth-scoreTip.offsetWidth-6))+"px";
  scoreTip.style.top=(above<6||(lastLine&&fitsBelow)?below:above)+"px";
});
for(const event of ["pointerout","pointerdown","scroll"])$("text").addEventListener(event,hideScore);
window.addEventListener("blur",hideScore);
window.addEventListener("resize",hideScore);
document.addEventListener("keydown",hideScore);
// Scores saturate on clear speech. Rounding should never suggest certainty.
function scoreLabel(score){
  const n=Math.round(score*100);
  if(n===100)return ">99%";
  if(n===0&&score>0)return "<1%";
  return n+"%";
}
// Render the original text only. The numeric tooltip lives outside the
// transcript so selection, text search and exports operate on speech alone.
function drawWords(line,segment,expr=null){
  const text=expr?segment.text.normalize("NFC"):segment.text;
  const scores=$("confidence").checked&&segment.confidence;
  const words=Array.isArray(scores)?Array.from(text.matchAll(/\S+/gu)):[];
  const scored=words.length>0&&words.length===scores.length;
  if(!expr&&!scored){line.textContent=text;return}

  // One search result may span several word wrappers. Keep all its marks
  // together for counting, highlighting and navigating matches.
  const fragment=document.createDocumentFragment();
  const matches=expr?text.matchAll(expr):null;
  let found=matches?.next().value, offset=0, marks;
  function append(parent,limit){
    while(offset<limit){
      if(!found||found.index>=limit){
        parent.append(text.slice(offset,limit));
        offset=limit;
        return;
      }
      if(offset<=found.index){
        if(offset<found.index)parent.append(text.slice(offset,found.index));
        offset=found.index;
        marks=[];
        hits.push(marks);
      }
      const mark=document.createElement("mark");
      const end=found.index+found[0].length;
      mark.textContent=text.slice(offset,Math.min(end,limit));
      parent.append(mark);
      marks.push(mark);
      offset=Math.min(end,limit);
      if(offset===end)found=matches.next().value;
    }
  }
  if(scored)words.forEach((word,index)=>{
    const score=scores[index];
    if(!Number.isFinite(score)||score<0||score>1)return;
    append(fragment,word.index);
    const span=document.createElement("span");
    span.className="scored";
    span.title=""; // Suppress the segment play hint while inspecting this word.
    span.dataset.confidence=scoreLabel(score);
    span.style.color=scoreColors[scoreBand(score)];
    span.dataset.score=String(+score.toPrecision(8));
    span.setAttribute("aria-description",t("confidence")+" "+span.dataset.confidence);
    append(span,word.index+word[0].length);
    fragment.append(span);
  });
  append(fragment,text.length);
  line.replaceChildren(fragment);
}
function search(scroll=true){
  hideScore();
  const query=$("query").value.normalize("NFC");
  const previous=match;
  hits=[];
  const expr=query?new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g,"\\$&"),"giu"):null;
  $("text").querySelectorAll("p").forEach((line,i)=>drawWords(line,segments[i],expr));
  match=-1;
  selectMatch(scroll?0:Math.min(Math.max(0,previous),hits.length-1),scroll);
}
function selectMatch(i,scroll=true){
  hits[match]?.forEach(mark=>mark.classList.remove("chosen"));
  match=hits.length?(i+hits.length)%hits.length:-1;
  if(match>=0){
    hits[match].forEach(mark=>mark.classList.add("chosen"));
    if(scroll)hits[match][0].scrollIntoView({block:"center"});
  }
  $("matches").textContent=!$("query").value?"":hits.length?(match+1)+" / "+hits.length:t("noMatch");
  $("prevMatch").disabled=$("nextMatch").disabled=!hits.length;
}
function findText(){
  $("findBar").hidden=false;
  $("query").placeholder=t("find");
  $("query").focus();
  $("query").select();
  search();
}
$("query").oninput=()=>search();
$("query").onkeydown=e=>{
  if(e.key==="Enter"){e.preventDefault();selectMatch(match+(e.shiftKey?-1:1));}
  if(e.key==="Escape"){e.preventDefault();e.stopPropagation();closeFind();syncMenus();}
};
$("prevMatch").onclick=()=>selectMatch(match-1);
$("nextMatch").onclick=()=>selectMatch(match+1);
$("dismissSearch").onclick=closeFind;

function tree(){
  const mac=isMac(), skip=prefs?.skip??5;
  const ready=!busy&&!saving, has=!!segments.length, play=!!source&&!busy;
  const timed=play&&has&&$("timestamps").checked;
  const modal=!!document.querySelector("dialog[open]");
  const input=$("query")===document.activeElement;
  const separator={};
  const item=(id,text=t(id),shortcut=null,enabled=true,checked)=>({
    id,text,shortcut,disabled:!enabled||(modal&&!["close","quit","copy","selectAll"].includes(id)),checked
  });
  const group=(id,children,text=t(id),enabled=true)=>({id,text,children,disabled:!enabled});
  const settings=item("settings",t("settings"),"CmdOrCtrl+Comma");
  const quit=item("quit",t(mac?"quit":"exit"),"CmdOrCtrl+Q");
  const about=item("about");
  const result=[];
  if(mac)result.push(group("appMenu",[about,separator,settings,separator,item("hide"),item("hideOthers"),item("showAll"),separator,quit],"Sámi Scribe"));
  const fileItems=[
    item("new",t("new"),"CmdOrCtrl+N",ready),
    item("open",t("open"),"CmdOrCtrl+O",ready),
    item("addFiles",t("addFiles")+"…",null,ready&&!!file),
    group("recent",[
      ...recent.map((path,i)=>item("recent-"+i,path,null,ready)),
      ...(recent.length?[separator]:[]),
      item("remember",t("remember"),null,true,prefs?.remember??false),
      item("forget",t("forget"),null,recent.length>0)
    ],t("recent"),ready),separator,
    item("save",t("save"),"CmdOrCtrl+S",has&&ready),
    group("exportAs",formats.map(f=>item("export-"+f,fileLabel(f),null,has&&ready)),t("exportAs"),has&&ready),
    item("saveRecording",t("saveRecording"),null,recording()&&ready),
    separator,item("close",t("close"),"CmdOrCtrl+W")
  ];
  if(!mac)fileItems.push(quit);
  result.push(group("fileMenu",fileItems));
  const edits=[
    ...(mac?[item("cut")]:[]),
    item("copy",t("copy"),"CmdOrCtrl+C",input||has||modal),
    ...(mac?[item("paste")]:[]),
    item("copyAll",t("copyAll"),"CmdOrCtrl+Shift+C",has),
    item("selectAll",t("selectAll"),"CmdOrCtrl+A",input||has||modal),separator,
    item("find",t("find"),"CmdOrCtrl+F",has),
    item("nextMatch",t("nextMatch"),"CmdOrCtrl+G",hits.length>0),
    item("prevMatch",t("prevMatch"),"CmdOrCtrl+Shift+G",hits.length>0),
    separator,item("clear",t("clearTranscript")+"…",null,ready&&(has||recording()))
  ];
  if(!mac)edits.push(separator,settings);
  result.push(group("editMenu",edits));
  result.push(group("viewMenu",[
    item("time",t("showTime"),"CmdOrCtrl+T",true,$("timestamps").checked),
    item("continuous",t("continuous"),null,multiple(),continuous()),
    item("labels",t("showLabels"),"CmdOrCtrl+Shift+D",!busy&&has&&usedSpeakers,has&&usedSpeakers&&$("speakers").checked),
    item("showConfidence",t("showConfidence"),null,true,$("confidence").checked),
    item("follow",t("follow"),null,true,follow),separator,
    item("zoomIn",t("zoomIn"),"CmdOrCtrl+Equal",zoom<2),
    item("zoomOut",t("zoomOut"),"CmdOrCtrl+Minus",zoom>.7),
    item("actual",t("actual"),"CmdOrCtrl+Digit0"),
    item("full",t(full?"leaveFull":"full"),mac?"Ctrl+Cmd+KeyF":"F11")
  ]));
  result.push(group("transcriptionMenu",[
    item("record",t(busy&&live?"stop":"start"),"CmdOrCtrl+R",!saving&&!stopping&&(!busy||live)),
    item("pauseCapture",t(micState==="paused"||micState==="resuming"?"resumeRecording":"pauseRecording"),"CmdOrCtrl+Shift+P",busy&&live&&!stopping&&!$("pauseRecording").disabled),
    item("continueRecording",t("continueRecording"),null,ready&&recording()),
    item("transcribe",t(multiple()?"transcribeAll":"transcribeFile"),"CmdOrCtrl+Enter",ready&&!!file),
    item("cancelJob",t("cancelJob"),"Escape",busy&&!live&&!stopping),separator,
    group("microphones",Array.from($("device").options,(option,i)=>
      item("mic-"+i,option.text,null,!busy,option.selected)),t("input"),!busy),
    item("analyze",t("analyze"),null,!busy,diarize),
    separator,item("again",t("again"),"CmdOrCtrl+Shift+R",ready&&play&&(has||recording()))
  ]));
  const background=!document.hasFocus();
  const typing=background||input||modal||document.activeElement.matches('select,input,[role="button"],button:focus-visible');
  result.push(group("playbackMenu",[
    item("play",t(playback?.playing?"pause":"play"),typing?null:"Space",play),
    item("restart",t("restart"),typing?null:"Shift+Space",play),
    separator,
    item("previous",t("previous"),(background||input)?null:"CmdOrCtrl+ArrowLeft",timed),
    item("next",t("next"),(background||input)?null:"CmdOrCtrl+ArrowRight",timed),
    item("back",t("skipBack",{n:skip}),typing?null:"ArrowLeft",play),
    item("ahead",t("skipAhead",{n:skip}),typing?null:"ArrowRight",play),
    separator,group("speed",speeds.map((n,i)=>item("speed-"+i,speedLabel(n),null,true,speed===n)))
  ]));
  result.push(group("windowMenu",[
    item("minimize",t("minimize"),mac?null:"Ctrl+M"),item("zoomWindow"),item("bringAll")
  ]));
  result.push(group("helpMenu",[
    item("help"),item("shortcuts"),item("supported"),item("accuracy"),item("licenses"),
    separator,item("updates",t("updates"),null,!checking),item("issues"),...(!mac?[separator,about]:[])
  ]));
  return result;
}
function syncMenus(force=false){
  if(!platform)return;
  const items=tree(), state=JSON.stringify(items);
  if(force||state!==lastMenu){lastMenu=state;send("menus",{items});}
}
function flatten(items){
  return items.flatMap(i=>i.children?flatten(i.children):i.id?[i]:[]);
}
function shortcutLabel(value){
  const mac=isMac();
  const names={CmdOrCtrl:mac?"⌘":"Ctrl",Cmd:"⌘",Ctrl:mac?"⌃":"Ctrl",Shift:mac?"⇧":"Shift",
    Digit0:"0",Enter:mac?"↩":"Enter",ArrowLeft:"←",ArrowRight:"→",Equal:"+",Minus:"−",Comma:",",Escape:"Esc",KeyF:"F"};
  return value.split("+").map(v=>names[v]||v).join(mac?"":"+");
}
function guide(title,paragraphs,link,linkText){
  const dialog=$("guide"), body=$("guideBody");
  $("guideTitle").textContent=title;
  body.replaceChildren();
  for(const text of paragraphs){
    const p=document.createElement("p");
    p.textContent=text;
    body.append(p);
  }
  $("guideLink").hidden=!link;
  $("guideLink").textContent=linkText||"";
  $("guideLink").onclick=()=>send("browse",{page:link});
  if(!dialog.open)dialog.showModal();
  body.scrollTop=0;
}
function shortcuts(){
  const groups=tree(),body=$("guideBody");
  guide(t("shortcuts"),[]);
  for(const group of groups){
    const extra={exportAs:"CmdOrCtrl+Shift+E",play:"Space",restart:"Shift+Space",back:"ArrowLeft",ahead:"ArrowRight",
      previous:"CmdOrCtrl+ArrowLeft",next:"CmdOrCtrl+ArrowRight",minimize:"CmdOrCtrl+M",hide:"Cmd+H",paste:"Cmd+V",cut:"Cmd+X"};
    const items=group.children.filter(i=>i.shortcut||extra[i.id]);
    if(!items.length)continue;
    const h=document.createElement("h3");h.textContent=group.text;body.append(h);
    for(const entry of items){
      const row=document.createElement("div"),kbd=document.createElement("kbd");
      row.className="shortcut";
      kbd.textContent=shortcutLabel(entry.shortcut||extra[entry.id]);
      row.append(entry.text,kbd);body.append(row);
    }
  }
}
function updateResult(result){
  checking=false;
  if(!$("guide").open||$("guideTitle").textContent!==t("updates"))return;
  guide(t("updates"),["Sámi Scribe "+version,result?(result[1]?t("updateReady")+" "+result[0]:t("upToDate")):t("updateError")],"latest",t("latest"));
}
function jump(delta){
  const pos=playback?.position??0;
  let index=segments.findIndex(s=>(s.fileIndex??0)>selectedFile||
    ((s.fileIndex??0)===selectedFile&&s.start>pos+.001));
  if(index<0)index=segments.length;
  if(delta<0){
    index--;
    if(index>=0&&(segments[index].fileIndex??0)===selectedFile&&pos<segments[index].end)index--;
  }
  if(index>=segments.length)return;
  listenSegment(segments[Math.max(0,index)]);
}
function command(id){
  // A native accelerator may arrive while a picker or confirmation is opening.
  const activeDialog=document.querySelector("dialog[open]");
  if(activeDialog&&["close","quit"].includes(id)){
    if(activeDialog.id==="confirm")return;
    activeDialog.close();
    if(id==="close")return;
  }
  const action=flatten(tree()).find(i=>i.id===id);
  if(!action||action.disabled){syncMenus(true);return}
  lastMenu="";
  switch(id){
    case "settings": send("settings");break;
    case "new":confirmDiscard("replace",resetSession);break;
    case "open":send("choose");break;
    case "addFiles":$("addFiles").click();break;
    case "continuous":$("continuous").click();break;
    case "forget":send("forget");break;
    case "remember":send("applySettings",{prefs:{...prefs,remember:!prefs.remember},language});break;
    case "save":save(prefs.format);break;
    case "saveRecording":save("wav");break;
    case "close":case "quit":requestClose(id);break;
    case "copy":{
      const input=$("query");
      const text=document.activeElement===input?input.value.slice(input.selectionStart,input.selectionEnd):window.getSelection()?.toString();
      if(text)send("copy",{text});
      break;
    }
    case "copyAll":$("copyText").click();break;
    case "selectAll":{
      if(document.activeElement===$("query"))$("query").select();
      else {
        const range=document.createRange(),selection=window.getSelection();
        range.selectNodeContents(activeDialog||$("text"));
        selection.removeAllRanges();selection.addRange(range);
      }
      break;
    }
    case "clear":$("clear").click();break;
    case "find":findText();break;
    case "nextMatch":case "prevMatch":selectMatch(match+(id==="nextMatch"?1:-1));break;
    case "time":$("timestamps").click();break;
    case "labels":$("speakers").click();break;
    case "showConfidence":$("confidence").click();break;
    case "follow":follow=!follow;current=-1;render();break;
    case "analyze":
      diarize=!diarize;
      if(!usedSpeakers||!segments.length)$("speakers").checked=diarize;
      controls();break;
    case "zoomIn":case "zoomOut":case "actual":
      zoom=id==="actual"?1:Math.max(.7,Math.min(2,Math.round((zoom+(id==="zoomIn"?.1:-.1))*10)/10));
      send("zoom",{factor:zoom});break;
    case "full":case "minimize":case "zoomWindow":case "bringAll":
      if(id==="full")full=!full;
      send("window",{action:id});break;
    case "record":
      if(busy)$("start").click();
      else requestRecording();
      break;
    case "pauseCapture":$("pauseRecording").click();break;
    case "continueRecording":startLive(true);break;
    case "transcribe":case "again":{
      const replay=recording();
      confirmDiscard("replace",()=>{chooseMode(false);begin(replay);},()=>{},replay);
      break;
    }
    case "cancelJob":$("start").click();break;
    case "play":$("togglePlay").click();break;
    case "restart":restartPlayback();break;
    case "previous":jump(-1);break;
    case "next":jump(1);break;
    case "back":case "ahead":{
      const seconds=playerPosition()+(id==="ahead"?1:-1)*prefs.skip;
      seekTo(Math.max(0,Math.min(playerDuration()??Infinity,seconds)));
      break;
    }
    case "help":guide(t("help"),["guide1","queueHelp","guide2","confidenceHelp","guide3"].map(k=>t(k)));break;
    case "shortcuts":shortcuts();break;
    case "supported":guide(t("supported"),["WAV · MP3 · M4A · FLAC · AAC · Ogg · AIFF · CAF · MP4 · MKV",t("formatInfo")]);break;
    case "accuracy":guide(t("accuracy"),[t("modelsInfo")],"accuracy",t("results"));break;
    case "licenses":case "about":$("about").click();break;
    case "issues":send("browse",{page:"issues"});break;
    case "updates":checking=true;guide(t("updates"),[t("checking")]);send("checkUpdates");break;
    default:{
      const [type,value]=id.split("-");
      if(type==="recent")send("recent",{index:Number(value)});
      if(type==="export")save(value);
      if(type==="mic"){
        $("device").selectedIndex=Number(value);
        inputOverride=$("device").value;
      }
      if(type==="speed")setSpeed(speeds[Number(value)]);
    }
  }
  syncMenus();
}
function handleShortcut(e){
  if(e.defaultPrevented||e.isComposing||e.altKey||!platform)return;
  const key=e.code;
  const primary=isMac()?e.metaKey:e.ctrlKey;
  if(key==="Escape"&&!$("findBar").hidden&&!document.querySelector("dialog[open]")){
    e.preventDefault();closeFind();return;
  }
  if(primary&&e.shiftKey&&key==="KeyE"){
    e.preventDefault();
    if(!busy&&!saving&&!document.querySelector("dialog[open]"))$("export").click();
    return;
  }
  const mods=[primary?"CmdOrCtrl":null,e.shiftKey?"Shift":null].filter(Boolean);
  if((e.metaKey||e.ctrlKey)&&!primary)return;
  const code=key.replace(/^Key/,"");
  const shortcut=[...mods,code].join("+");
  let action=flatten(tree()).find(i=>i.shortcut===shortcut&&!i.disabled);
  if(primary&&key==="Equal")action={id:"zoomIn"};
  if(!action)return;
  e.preventDefault();
  if(!e.repeat||["ahead","back","zoomIn","zoomOut"].includes(action.id))command(action.id);
}
document.addEventListener("keydown",handleShortcut);
for(const event of ["blur","focus"]){
  window.addEventListener(event,()=>queueMicrotask(()=>syncMenus()));
}
for(const event of ["click","change","input","close","focusin","focusout"]){
  document.addEventListener(event,()=>queueMicrotask(()=>syncMenus()),true);
}
window.receive=msg=>{
  const playing=playback?.playing;
  receiveEvent(msg);
  if(msg.event!=="meter"&&msg.event!=="progress"&&(msg.event!=="playback"||playing!==playback?.playing))syncMenus();
};
localize(language);
send("ready");
