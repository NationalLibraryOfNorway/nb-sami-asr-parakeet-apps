// Run with Node and Playwright's Chromium. This drives the real desktop page
// with deterministic native messages, without a microphone or the models.
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright");
const read = file => fs.readFileSync(path.join(__dirname, "..", file),"utf8");
const html = read("desktop/ui/index.html")
  .replace("/*CATALOG*/", read("desktop/ui/locales.json"))
  .replace("<!--APP_ICON-->", read("assets/icon.svg"))
  .replace("/*CSS*/", read("desktop/ui/style.css"))
  .replace("/*JS*/", read("desktop/ui/app.js"))
  .replace("/*QUEUE*/", ()=>read("desktop/ui/queue.js"))
  .replace("/*COMMANDS*/", ()=>read("desktop/ui/commands.js"));

async function check(browser,width,height){
  const page = await browser.newPage({viewport:{width,height}});
  const errors = [];
  page.on("pageerror", e=>errors.push(e.message));
  page.setDefaultTimeout(3000);
  await page.evaluate(()=>{
    window.sent=[];
    window.ipc={postMessage:s=>window.sent.push(JSON.parse(s))};
  });
  await page.setContent(html);
  const event = data=>page.evaluate(m=>window.receive(m),data);
  const last = ()=>page.evaluate(()=>sent.at(-1));
  const click = selector=>page.locator(selector).click();
  const clock = (position,playing=true,source=1)=>event({
    event:"playback",playing,position,duration:24.6,source
  });
  const result = process.env.SAMI_TEST_JSON ?
    JSON.parse(fs.readFileSync(process.env.SAMI_TEST_JSON,"utf8")) :
    {segments:[
      {start:.24,end:9.36,text:"Ášši & <beaivi>",speaker:1},
      {start:9.36,end:10.88,text:"Takk.",speaker:1},
      {start:11.92,end:21.025,text:"Sápmi",speaker:2}
    ]};
  const shots = process.env.SAMI_SCREENSHOTS;
  const snapshot = name=>shots && page.screenshot({path:path.join(shots,name+"-"+width+".png")});
  for(const lang of ["se","nb","nn","en"]){
    await page.selectOption("#language",lang);
    const notice=page.locator("#empty .experimental");
    const message=JSON.parse(read("desktop/ui/locales.json"))[lang].experimentalNotice;
    assert.equal(await notice.textContent(),message);
    assert.ok(await notice.evaluate(el=>{
      const r=el.getBoundingClientRect(),box=el.parentElement.getBoundingClientRect();
      return r.height>0 && r.bottom<=box.bottom && r.top>=box.top && r.right<=box.right;
    }));
    if(lang==="en")await snapshot("desktop-welcome");
    await click("#about");
    assert.equal(await page.textContent("#credits .experimental"),message);
    await click("#credits .primary");
  }
  assert.equal(await page.isChecked("#timestamps"),true);
  assert.equal(await page.isVisible("#player"),false);
  await event({event:"offerFile"});
  assert.deepEqual(await last(),{cmd:"acceptFile",accept:true});
  await clock(0,false);
  await event({event:"file",source:1,name:"Davvisámegiella.wav",size:786432});
  assert.equal(await page.isVisible("#change"),true);
  assert.equal(await page.isEnabled("#seek"),true);
  assert.equal(await page.locator("#exportAudio").evaluate(b=>b.hidden),true);
  await snapshot("preview");
  await click("#change");
  assert.equal((await last()).cmd,"choose");
  await click("#togglePlay");
  assert.deepEqual(await last(),{cmd:"play",from:null});
  await clock(1);
  await click("#togglePlay");
  assert.equal((await last()).cmd,"pause");
  await clock(1,false);
  await click("#speakers");
  await click("#start");
  assert.equal((await last()).live,false);
  assert.equal(await page.isVisible("#player"),false);
  await event({event:"text",...result});
  assert.equal(await page.locator(".jump").count(),0);
  await event({event:"done"});
  await click("#text>div:nth-child(2) p");
  assert.deepEqual(await last(),{cmd:"play",from:result.segments[1].start});
  const active = ()=>page.locator("#text .current p").allTextContents();
  await clock(9.4);
  assert.deepEqual(await active(),[result.segments[1].text]);
  await clock(11);
  assert.deepEqual(await active(),[]);
  await clock(12.1);
  assert.deepEqual(await active(),[result.segments[2].text]);
  await clock(3,true,0); // queued update from a previously selected file
  assert.deepEqual(await active(),[result.segments[2].text]);
  await page.mouse.move(2,2);
  for(const lang of ["se","nb","nn","en"]){
    await page.selectOption("#language",lang);
    assert.deepEqual(await active(),[result.segments[2].text]);
    assert.ok(await page.evaluate(()=>document.querySelector("#player").scrollWidth<=document.querySelector("#player").clientWidth));
    await snapshot("desktop-"+lang);
  }
  await click("#restart");
  assert.deepEqual(await last(),{cmd:"play",from:0});
  await clock(.5);
  assert.deepEqual(await active(),[result.segments[0].text]);
  await clock(2,false);
  assert.deepEqual(await active(),[]);
  await page.locator(".jump").first().press("Enter");
  assert.equal((await last()).from,result.segments[0].start);
  await click("#timestamps");
  assert.equal(await page.locator(".jump").count(),0);
  async function save(format){
    await click("#export");
    await click('[data-format="'+format+'"]');
    const out=await last();
    assert.equal(out.cmd,"save");
    assert.equal(out.format,format);
    return out.text;
  }
  const txt=await save("txt");
  assert.ok(txt.startsWith("Speaker 1: "));
  assert.equal(JSON.parse(await save("json"))[0].speaker,1);
  assert.match(await save("srt"),/^1\n00:00:00,240 --> 00:00:09,360\nSpeaker 1: /);
  const vtt=await save("vtt");
  assert.match(vtt,/^WEBVTT\n\n00:00:00\.240 --> 00:00:09\.360\nSpeaker 1: /);
  if(!process.env.SAMI_TEST_JSON)assert.ok(vtt.includes("Ášši &amp; &lt;beaivi&gt;"));
  // Use Chromium's subtitle parser to check rendered characters and cue times.
  // The app restricts media sources. Read the downloaded file on a blank page.
  const viewer=await browser.newPage();
  const cues=await viewer.evaluate(text=>new Promise((resolve,reject)=>{
    const video=document.createElement("video"), track=document.createElement("track");
    const url=URL.createObjectURL(new Blob([text],{type:"text/vtt"}));
    const timeout=setTimeout(()=>reject(Error("Timed out reading WebVTT")),3000);
    track.kind="subtitles";
    track.srclang="se";
    track.onload=()=>{
      clearTimeout(timeout);
      resolve(Array.from(track.track.cues,c=>[c.startTime,c.endTime,c.getCueAsHTML().textContent]));
      URL.revokeObjectURL(url);
      video.remove();
    };
    track.onerror=()=>reject(Error("Invalid WebVTT"));
    track.src=url;
    video.append(track);
    document.body.append(video);
    track.track.mode="hidden";
  }),vtt);
  await viewer.close();
  const toMillis=t=>Math.round(t*1000)/1000;
  assert.deepEqual(cues,result.segments.map(s=>[
    toMillis(s.start),toMillis(s.end),(s.speaker?"Speaker "+s.speaker+": ":"")+s.text
  ]));
  await click("#speakers");
  assert.ok(!(await save("vtt")).includes("Speaker 1"));
  await event({event:"offerFile"});
  await click('#confirm [value="cancel"]');
  await page.waitForFunction(()=>sent.at(-1).cmd==="acceptFile");
  assert.equal((await last()).accept,false);
  assert.equal(await page.locator("#text>div").count(),result.segments.length);
  await click("#timestamps");
  await click("#live");
  await click("#start");
  await click("#replace");
  await page.waitForFunction(()=>sent.at(-1).cmd==="start");
  assert.equal((await last()).live,true);
  await event({event:"listening"});
  await event({event:"text",...result});
  await click("#start");
  await event({event:"done",source:3});
  await clock(12.3,true,3);
  await click("#export");
  await snapshot("live-export");
  await click("#exportAudio");
  assert.deepEqual(await last(),{cmd:"saveRecording"});
  assert.deepEqual(await active(),[result.segments[2].text]);
  for(const f of ["txt","srt","vtt","json"])assert.ok((await save(f)).includes(result.segments[2].text));
  await click("#clear");
  await click("#replace");
  await page.waitForFunction(()=>sent.at(-1).cmd==="clear");
  assert.equal(await page.isVisible("#player"),false);
  await event({event:"offerFile"});
  await event({event:"file",source:4,name:"new.wav",size:6});
  await clock(0,false,4);
  await page.locator("#seek").press("ArrowRight");
  assert.equal((await last()).cmd,"seek");
  assert.equal(await page.locator("#text>div").count(),0);
  // Seek across several pages and the one-hour boundary in both directions.
  await click("#start");
  const segments=Array.from({length:2200},(_,i)=>({
    start:i*4+.81,end:i*4+3.99,text:i+" "+result.segments[0].text
  }));
  await event({event:"text",segments});
  await event({event:"done"});
  for(const i of [0,1800,1801,2199,440,0]){
    await event({event:"playback",playing:true,source:4,position:i*4+1,duration:8800});
    assert.deepEqual(await active(),[segments[i].text]);
    assert.ok(await page.locator("#text .current").evaluate(row=>{
      const box=row.getBoundingClientRect(), view=row.parentElement.getBoundingClientRect();
      return box.top>=view.top-1 && box.bottom<=view.bottom+1;
    }));
  }
  const longSrt=await save("srt");
  assert.equal(longSrt.split(" --> ").length,segments.length+1);
  assert.ok(longSrt.includes("02:26:36,810 --> 02:26:39,990"));
  assert.deepEqual(errors,[]);
  await page.close();
  console.log("Passed desktop preview, continuous playback, replacement, live and file exports",width,height);
}
// Test the same menu model that the three native menu implementations consume.
async function commands(browser, platform){
  const page=await browser.newPage({viewport:{width:815,height:590}});
  const errors=[];
  page.setDefaultTimeout(4000);
  page.on("pageerror",e=>errors.push(e.message));
  await page.evaluate(()=>{
    window.sent=[];
    window.ipc={postMessage:s=>window.sent.push(JSON.parse(s))};
  });
  await page.setContent(html);
  const event=data=>page.evaluate(m=>window.receive(m),data);
  const command=id=>event({event:"command",id});
  const readMenus=()=>page.evaluate(()=>sent.filter(x=>x.cmd==="menus").at(-1).items);
  const last=()=>page.evaluate(()=>sent.filter(x=>x.cmd!=="menus").at(-1));
  const click=sel=>page.locator(sel).click();
  const press=key=>page.keyboard.press(key);
  const primary=platform==="macos"?"Meta":"Control";
  const prefs={speed:1.25,device:"External",format:"srt",skip:15,speakers:true,follow:false,remember:true,timestamps:true};
  const prefEvent={event:"preferences",language:"en",prefs,platform,recent:["/Library/á & č.wav"],version:"0.4.0"};
  const result={event:"text",segments:[
    {start:1,end:3,text:"Máŋga sáni & <b> GO",speaker:1},
    {start:4,end:7,text:"gO Sáni.",speaker:2}
  ]};
  // Menus and Settings must work before the audio driver responds.
  await event(prefEvent);
  assert.equal(await page.inputValue("#device"),"");
  assert.ok((await readMenus()).some(group=>group.id==="fileMenu"));
  const devices={event:"devices",names:["Built-in","External"]};
  await event(devices);
  assert.equal(await page.inputValue("#device"),"External");
  await command("mic-0");
  await event(devices);
  assert.equal(await page.inputValue("#device"),"");
  await page.selectOption("#device","Built-in");
  await event(devices);
  assert.equal(await page.inputValue("#device"),"Built-in");
  assert.equal(await page.inputValue("#rate"),"1.25");
  const groups=await readMenus();
  assert.equal(groups[0].id,platform==="macos"?"appMenu":"fileMenu");
  assert.ok(groups[0].children.some(i=>i.id==="quit"));
  assert.equal(await page.evaluate(()=>flatten(tree()).find(i=>i.id==="save").disabled),true);
  await command("recent-0");
  assert.deepEqual(await last(),{cmd:"recent",index:0});
  await event({event:"file",source:1,name:"á & č.wav",size:50});
  await command("transcribe");
  assert.equal((await last()).speakers,true);
  await event(result);
  await event({event:"done"});
  await press(primary+"+f");
  await page.locator("#query").fill("sa\u0301ni");
  assert.equal(await page.locator("mark").count(),2);
  assert.equal(await page.locator("#text p b").count(),0);
  await press("Enter");
  assert.equal(await page.textContent("#matches"),"2 / 2");
  await press("Shift+Enter");
  assert.equal(await page.textContent("#matches"),"1 / 2");
  await page.locator("#query").fill("<b>");
  assert.equal(await page.textContent("#matches"),"1 / 1");
  await page.locator("#query").fill("[.*");
  assert.equal(await page.textContent("#matches"),"No matches");
  await press("Escape");
  assert.equal(await page.isVisible("#findBar"),false);
  await command("speed-5");
  assert.deepEqual(await last(),{cmd:"speed",speed:2});
  await event({event:"playback",playing:true,position:1.1,duration:20,source:1});
  await command("next");
  assert.deepEqual(await last(),{cmd:"play",from:4});
  await command("ahead");
  assert.equal((await last()).seconds,16.1);
  await command("back");
  assert.equal((await last()).seconds,0);
  await command("labels");
  await command("save");
  assert.equal((await last()).format,"srt");
  assert.ok(!(await last()).text.includes("Speaker"));
  await event({event:"saveResult",status:"cancel"});
  await command("close");
  await click("#protect");
  await page.waitForFunction(()=>saving!==null);
  await event({event:"saveResult",status:"error"});
  assert.equal(await page.locator("#text>div").count(),2);
  await command("quit");
  await click('#confirm [value="cancel"]');
  await page.waitForFunction(()=>!document.querySelector("dialog[open]"));
  assert.equal(await page.locator("#text>div").count(),2);
  await command("new");
  await click("#replace");
  await page.waitForFunction(()=>!segments.length);
  await command("record");
  assert.equal((await last()).live,true);
  await event(result);
  await command("quit");
  await click("#replace");
  await page.waitForFunction(()=>stopping);
  await event({event:"done",source:3});
  await click("#protect");
  await page.waitForFunction(()=>saving!==null);
  assert.equal((await last()).format,"srt");
  await event({event:"saveResult",status:"saved"});
  assert.equal((await last()).cmd,"saveRecording");
  await event({event:"saveResult",status:"cancel"});
  await command("again");
  await click("#replace");
  await page.waitForFunction(()=>busy);
  assert.equal((await last()).repeat,true);
  assert.equal((await last()).live,false);
  await event(result);
  await event({event:"done"});
  await command("quit");
  await click("#protect");
  await page.waitForFunction(()=>saving!==null);
  await event({event:"saveResult",status:"saved"});
  await event({event:"saveResult",status:"saved"});
  assert.deepEqual(await last(),{cmd:"finishClose",quit:true});
  for(const language of ["se","nb","nn","en"]){
    await event({...prefEvent,language});
    for(const id of ["shortcuts","help","accuracy","supported"]){
      await command(id);
      assert.equal(await page.isVisible("#guide"),true);
      assert.ok((await page.textContent("#guideBody")).length>15);
      await click("#guide button.primary");
    }
  }
  // An audio-only recording (silence or unrecognized speech) must remain exportable.
  await command("record");
  await event({event:"done",source:4});
  await click("#export");
  assert.equal(await page.isDisabled('[data-format="srt"]'),true);
  await click("#exportAudio");
  assert.deepEqual(await last(),{cmd:"saveRecording"});
  await event({event:"saveResult",status:"cancel"});
  await command("quit");
  await click("#protect");
  await page.waitForFunction(()=>saving!==null);
  assert.deepEqual(await last(),{cmd:"saveRecording"});
  await event({event:"saveResult",status:"saved"});
  assert.deepEqual(await last(),{cmd:"finishClose",quit:true});
  // Reject malformed IPC fields even if the page itself can use the menu.
  // One non-string shortcut can prevent the entire native bar from loading.
  const checkMenu=items=>{
    for(const entry of items){
      if(!Object.keys(entry).length)continue; // separator
      assert.equal(typeof entry.id,"string");
      assert.equal(typeof entry.text,"string",entry.id);
      assert.equal(typeof entry.disabled,"boolean",entry.id);
      if(entry.checked!==undefined)assert.equal(typeof entry.checked,"boolean",entry.id);
      if(entry.shortcut!=null)assert.equal(typeof entry.shortcut,"string",entry.id);
      if(entry.children)checkMenu(entry.children);
    }
  };
  for(const items of await page.evaluate(()=>sent.filter(x=>x.cmd==="menus").map(x=>x.items)))checkMenu(items);
  assert.deepEqual(errors,[]);
  await page.close();
  console.log("Passed menu, search, recording and save safeguards",platform);
}
// Drive the same confirmation, menu, keyboard and capture acknowledgements as
// the native app. The second take starts after all PCM, including trailing quiet.
async function recordingControls(browser){
  const page=await browser.newPage({viewport:{width:1110,height:740}});
  const errors=[];
  page.on("pageerror",e=>errors.push(e.message));
  page.setDefaultTimeout(3500);
  await page.evaluate(()=>{
    window.sent=[];
    window.ipc={postMessage:s=>window.sent.push(JSON.parse(s))};
  });
  await page.setContent(html);
  const event=data=>page.evaluate(m=>window.receive(m),data);
  const command=id=>event({event:"command",id});
  const last=()=>page.evaluate(()=>sent.filter(x=>x.cmd!=="menus").at(-1));
  const click=sel=>page.locator(sel).click();
  const cancel=async()=>{
    await click('#confirm [value="cancel"]');
    await page.waitForFunction(()=>!document.querySelector("dialog[open]"));
  };
  const shot=async name=>{
    if(process.env.SAMI_SCREENSHOTS){
      await page.mouse.move(1,1);
      await page.screenshot({animations:"disabled",path:path.join(process.env.SAMI_SCREENSHOTS,name+".png")});
    }
  };
  const prefs={speed:1,device:"",format:"srt",skip:5,speakers:true,follow:true,remember:true,timestamps:true};
  await event({event:"preferences",language:"en",prefs,platform:"macos",recent:[],version:"0.4.0"});
  const first={start:.24,end:3.26,text:"Bures boahtin Sápmái.",speaker:1};
  const second={start:4.75,end:6.25,text:"Ollu giitu!",speaker:1};
  const initial=()=>page.evaluate(()=>({source,segments,savedAudio,savedText}));
  await click("#start");
  assert.equal((await last()).append,false);
  assert.equal(await page.isDisabled("#pauseRecording"),true);
  await event({event:"listening",offset:0});
  await event({event:"meter",elapsed:4.5,peak:.5});
  await event({event:"text",segments:[first]});
  await click("#pauseRecording");
  assert.deepEqual(await last(),{cmd:"pauseRecording",paused:true});
  assert.equal(await page.isDisabled("#pauseRecording"),true);
  assert.equal(await page.isDisabled("#start"),false);
  await event({event:"recordingPaused",paused:true});
  await event({event:"meter",elapsed:36,peak:1});
  assert.equal(await page.textContent("#timer"),"00:00:04");
  assert.equal(await page.textContent("#pauseRecording span"),"Resume");
  await shot("desktop-paused");
  await page.keyboard.press("Meta+Shift+p");
  assert.deepEqual(await last(),{cmd:"pauseRecording",paused:false});
  await event({event:"recordingPaused",paused:false});
  assert.equal(await page.textContent("#pauseRecording span"),"Pause");
  await command("pauseCapture");
  assert.deepEqual(await last(),{cmd:"pauseRecording",paused:true});
  await event({event:"recordingPaused",paused:true});
  await click("#start");
  assert.equal((await last()).cmd,"stop");
  await event({event:"done",source:1});
  await event({event:"playback",playing:false,position:1,duration:4.5,source:1});
  assert.equal(await page.isVisible("#pauseRecording"),false);
  await click("#start");
  assert.equal(await page.isVisible("#append"),true);
  await shot("desktop-continue");
  await cancel();
  assert.deepEqual(await initial(),{source:1,segments:[first],savedAudio:false,savedText:false});
  // Clearing and closing may ask to save, but must never start a capture.
  for(const action of ["new","quit"]){
    await command(action);
    assert.equal(await page.isVisible("#append"),false);
    await cancel();
  }
  await command("record");
  await click("#append");
  await page.waitForFunction(()=>busy);
  assert.equal((await last()).append,true);
  assert.equal((await last()).live,true);
  assert.equal(await page.textContent("#timer"),"00:00:04");
  await event({event:"listening",offset:4.5});
  await event({event:"text",segments:[{...second,text:"Ollu",partial:true}]});
  await event({event:"text",segments:[second]});
  await event({event:"meter",elapsed:6.5,peak:.4});
  await click("#start");
  // The new playback clock may arrive before the job completion event.
  await event({event:"playback",playing:false,position:0,duration:6.5,source:2});
  await event({event:"done",source:2});
  const joined=[first,{...second,speaker:2}];
  assert.deepEqual(await initial(),{source:2,segments:joined,savedAudio:false,savedText:false});
  assert.equal(await page.textContent("#timer"),"00:00:06");
  await command("export-srt");
  const srt=(await last()).text;
  assert.equal(srt.split(" --> ").length,3);
  assert.ok(srt.includes("Speaker 1: "+first.text));
  assert.ok(srt.includes("00:00:04,750 --> 00:00:06,250\nSpeaker 2: "+second.text));
  await event({event:"saveResult",status:"saved"});
  await command("saveRecording");
  assert.equal((await last()).cmd,"saveRecording");
  await event({event:"saveResult",status:"saved"});
  await page.setViewportSize({width:815,height:590});
  for(const lang of ["se","nb","nn","en"]){
    await page.selectOption("#language",lang);
    await click("#start");
    assert.equal(await page.isVisible("#protect"),false);
    assert.ok(await page.locator("#append").evaluate(el=>el.clientWidth>=el.scrollWidth && !!el.textContent));
    await cancel();
  }
  // With both files saved, failure and empty takes must restore the prior
  // timeline and both save flags. The menu shortcut bypasses replacement.
  for(const failed of [true,false]){
    await command("continueRecording");
    assert.equal((await last()).append,true);
    await event({event:"listening",offset:6.5});
    if(failed){
      await event({event:"text",segments:[{...second,start:7,end:8}]});
      await event({event:"meter",elapsed:8.25,peak:.5});
      await event({event:"error",key:"appendError"});
    }else{
      await click("#start");
      await event({event:"done"});
    }
    assert.deepEqual(await initial(),{source:2,segments:joined,savedAudio:true,savedText:true});
    assert.equal(await page.textContent("#timer"),"00:00:06");
  }
  // Appending silence updates the WAV but leaves saved text intact.
  await command("continueRecording");
  await event({event:"listening",offset:6.5});
  await event({event:"text",segments:[]});
  await click("#pauseRecording");
  await event({event:"recordingPaused",paused:true});
  await click("#pauseRecording");
  await event({event:"resumeFailed"});
  await event({event:"done",source:3});
  assert.equal(await page.isVisible("#error"),true);
  assert.deepEqual(await initial(),{source:3,segments:joined,savedAudio:false,savedText:true});
  await click("#start");
  await click("#replace");
  await page.waitForFunction(()=>busy);
  assert.equal((await last()).append,false);
  assert.equal(await page.locator("#text>div").count(),0);
  assert.deepEqual(errors,[]);
  await page.close();
  console.log("Passed live pause, resume, append, export, rollback and replacement");
}

async function wordConfidence(browser){
  const page=await browser.newPage({viewport:{width:1110,height:740}});
  const errors=[];
  page.on("pageerror",error=>errors.push(error.message));
  page.setDefaultTimeout(4000);
  await page.evaluate(()=>{
    window.sent=[];
    window.ipc={postMessage:s=>window.sent.push(JSON.parse(s))};
  });
  await page.setContent(html);
  const event=data=>page.evaluate(m=>window.receive(m),data);
  const command=id=>event({event:"command",id});
  const last=()=>page.evaluate(()=>sent.filter(x=>x.cmd!=="menus").at(-1));
  const click=sel=>page.locator(sel).click();
  const scores=()=>page.locator("#text .scored").evaluateAll(nodes=>nodes.map(el=>
    [el.textContent,el.dataset.confidence,getComputedStyle(el).color]));
  const prefs={speed:1,device:"",format:"txt",skip:5,speakers:true,follow:true,remember:false,timestamps:true};
  const prefEvent={event:"preferences",language:"en",prefs,platform:"macos",recent:[],version:"0.4.0"};
  await event(prefEvent);
  assert.equal(await page.isChecked("#confidence"),false);
  await click("#start");
  await event({event:"listening",offset:0});
  const original={start:.24,end:3.26,text:"Buorre beaivi, Sápmi!",speaker:1,confidence:[0,.718,1]};
  const unscored={start:3.8,end:4.7,text:"Ollu giitu.",speaker:1};
  await event({event:"text",segments:[{...original,partial:true}]});
  assert.deepEqual(await scores(),[]);
  const height=await page.locator("#text p").first().evaluate(el=>el.offsetHeight);
  await click("#confidence");
  assert.deepEqual(await last(),{cmd:"applySettings",prefs:{...prefs,confidence:true},language:"en"});
  const enabled={...prefEvent,prefs:{...prefs,confidence:true}};
  await event(enabled);
  assert.deepEqual(await scores(),[["Buorre","0%","rgb(180, 35, 50)"],["beaivi,","72%","rgb(168, 71, 6)"],["Sápmi!",">99%","rgb(8, 115, 75)"]]);
  assert.deepEqual(await page.evaluate(()=>[0,.55,.72,.8,.86,.92,.99,1].map(scoreBand)),[0,1,2,3,4,5,6,6]);
  assert.equal(await page.locator("#text p").first().evaluate(el=>el.offsetHeight),height);
  assert.equal(await page.isVisible("#scoreLegend"),true);
  assert.equal(await page.isVisible("#scoreTip"),false);
  assert.equal(await page.locator("#text p").innerText(),original.text);
  await page.locator("#text .scored").nth(1).hover();
  assert.equal(await page.isVisible("#scoreTip"),true);
  assert.equal(await page.textContent("#scoreTip b"),"72%");
  assert.equal(await page.textContent("#scoreTip .raw"),"(0.718)");
  await page.locator("#timer").hover();
  assert.equal(await page.isVisible("#scoreTip"),false);
  assert.deepEqual(await page.evaluate(()=>[0,.001,.005,.5,.994,.995,1].map(scoreLabel)),
    ["0%","<1%","1%","50%","99%",">99%",">99%"]);
  const final={...original,confidence:[.99,null,.86]};
  const invalid={...unscored,confidence:[.728]};
  await event({event:"text",segments:[final,unscored,invalid]});
  await click("#start");
  await event({event:"done",source:1});
  await event({event:"playback",playing:true,source:1,position:.5,duration:5});
  assert.deepEqual(await scores(),[["Buorre","99%","rgb(8, 115, 75)"],["Sápmi!","86%","rgb(128, 100, 0)"]]);
  assert.equal(await page.locator("#text .current p").textContent(),original.text);
  await command("find");
  await page.fill("#query","re beaivi, Sá");
  assert.equal(await page.textContent("#matches"),"1 / 1");
  assert.equal((await page.locator("mark.chosen").allTextContents()).join(""),"re beaivi, Sá");
  await command("showConfidence");
  assert.deepEqual(await scores(),[]);
  assert.equal(await page.textContent("#matches"),"1 / 1");
  await command("showConfidence");
  await page.fill("#query","99%");
  assert.equal(await page.textContent("#matches"),"No matches");
  await click("#dismissSearch");
  assert.equal((await scores()).length,2);
  await click("#text .scored >> nth=1");
  assert.deepEqual(await last(),{cmd:"play",from:original.start});
  // A selected phrase, Copy All and every user-facing file must be score-free.
  const selected=await page.evaluate(()=>{
    const r=document.createRange(),selection=window.getSelection();
    r.selectNodeContents(document.querySelector("#text p"));
    selection.removeAllRanges();selection.addRange(r);
    return selection.toString();
  });
  assert.equal(selected,original.text);
  await command("copy");
  assert.deepEqual(await last(),{cmd:"copy",text:original.text});
  await page.evaluate(()=>window.getSelection().removeAllRanges());
  await click("#copyText");
  assert.ok((await last()).text.includes(original.text)&&!(await last()).text.includes("%"));
  for(const format of ["txt","srt","vtt","json"]){
    await command("export-"+format);
    const out=await last();
    assert.equal(out.format,format);
    assert.ok(out.text.includes(original.text)&&!out.text.includes("%")&&!out.text.includes("confidence"));
    await event({event:"saveResult",status:"saved"});
  }
  await command("continueRecording");
  await event({event:"listening",offset:5});
  const more={...original,start:5.25,end:6.25,text:"Giitu.",confidence:[.71]};
  await event({event:"text",segments:[more]});
  await click("#start");
  await event({event:"done",source:2});
  assert.deepEqual((await scores()).map(a=>a[1]),["99%","86%","71%"]);
  await event(prefEvent);
  assert.deepEqual(await scores(),[]);
  await event(enabled);
  assert.equal((await scores()).length,3);
  assert.equal(await page.evaluate(()=>sent.filter(x=>x.cmd==="start").length),2);
  // Validate a real file transcript when a two-speaker engine fixture is supplied.
  if(process.env.SAMI_SCORES_JSON){
    const fixture=JSON.parse(fs.readFileSync(process.env.SAMI_SCORES_JSON,"utf8")).segments;
    await event({event:"file",source:3,name:"Northern Sámi.wav",size:787240});
    await click("#start");
    await event({event:"text",segments:fixture});
    await event({event:"done"});
    await event({event:"playback",source:3,playing:false,position:0,duration:24.6});
    assert.deepEqual((await scores()).map(a=>a[1]),fixture.flatMap(s=>s.confidence.map(c=>c>=.995?">99%":c>0&&c<.005?"<1%":Math.round(c*100)+"%")));
    if(process.env.SAMI_LIVE_SCORES_JSON){
      const live=JSON.parse(fs.readFileSync(process.env.SAMI_LIVE_SCORES_JSON,"utf8")).segments;
      await page.evaluate(()=>resetSession());
      await click("#start");
      await event({event:"listening",offset:0});
      await event({event:"text",segments:live});
      await click("#start");
      await event({event:"done",source:4});
      await event({event:"playback",source:4,playing:false,position:0,duration:24.6});
      const values=live.flatMap(s=>s.confidence);
      const weakest=page.locator("#text .scored").nth(values.indexOf(Math.min(...values)));
      assert.equal((await scores()).length,values.length);
      await page.locator("#toast").waitFor({state:"hidden",timeout:5000});
      await weakest.hover();
      assert.equal(await page.isVisible("#scoreTip"),true);
      assert.ok(await page.locator("#scoreTip").evaluate(el=>{
        const r=el.getBoundingClientRect();
        return r.left>=0 && r.right<=innerWidth && r.top>=0 && r.bottom<=innerHeight;
      }));
      if(process.env.SAMI_SCREENSHOTS)
        await page.screenshot({path:path.join(process.env.SAMI_SCREENSHOTS,"desktop-confidence.png"),animations:"disabled"});
    }
  }
  for(const lang of ["se","nb","nn","en"]){
    await page.selectOption("#language",lang);
    await page.setViewportSize({width:815,height:590});
    assert.ok(await page.locator("#confidence").evaluate(el=>{
      const a=el.getBoundingClientRect(),b=el.closest("aside").getBoundingClientRect();
      return a.right<=b.right && a.bottom<=b.bottom && a.top>=b.top;
    }),lang+" confidence switch must be visible");
  }
  assert.deepEqual(errors,[]);
  await page.close();
  console.log("Passed word confidence, interim revisions, search, copy, export and continuation");
}

async function preferencesWindow(browser){
  const page=await browser.newPage({viewport:{width:530,height:435}});
  await page.evaluate(()=>{
    window.sent=[];
    window.ipc={postMessage:s=>window.sent.push(JSON.parse(s))};
  });
  await page.setContent(read("desktop/ui/settings.html").replace("/*CATALOG*/",read("desktop/ui/locales.json")));
  for(const language of ["se","nb","nn","en"]){
    await page.evaluate(language=>initialize({language,prefs:{speed:1.25,device:"External",format:"srt",skip:15,speakers:true,follow:false,remember:true,timestamps:true},hasRecent:true,devices:["External"]}),language);
    for(const tab of ["transcription","playback","general"]){
      await page.click('[data-tab="'+tab+'"]');
      const width=await page.evaluate(()=>document.body.scrollWidth);
      assert.ok(width<=530);
      if(tab==="transcription"){
        await page.locator("#confidence").check();
        assert.equal(await page.evaluate(()=>sent.at(-1).prefs.confidence),true);
        assert.ok(await page.locator("#done").evaluate(el=>el.getBoundingClientRect().bottom<=innerHeight));
      }
      if(process.env.SAMI_SCREENSHOTS)await page.screenshot({path:path.join(process.env.SAMI_SCREENSHOTS,"prefs-"+language+"-"+tab+".png")});
    }
    await page.selectOption("#format","vtt");
    const out=await page.evaluate(()=>sent.at(-1));
    assert.deepEqual([out.cmd,out.language,out.prefs.format,out.prefs.skip],["applySettings",language,"vtt",15]);
  }
  await page.close();
  console.log("Passed four-language Settings window");
}

(async()=>{
  const browser=await chromium.launch();
  try{
    await wordConfidence(browser);
    await require("./test_desktop_queue.cjs")(browser,html);
    await recordingControls(browser);
    await check(browser,1110,740);
    await check(browser,815,590);
    await preferencesWindow(browser);
    for(const platform of ["macos","windows","linux"])await commands(browser,platform);
  } finally {await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
