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
  .replace("/*JS*/", read("desktop/ui/app.js"));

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
  assert.equal(await page.isChecked("#timestamps"),true);
  assert.equal(await page.isVisible("#player"),false);
  await event({event:"offerFile"});
  assert.deepEqual(await last(),{cmd:"acceptFile",accept:true});
  await clock(0,false);
  await event({event:"file",source:1,name:"Davvisámegiella.wav",size:786432});
  assert.equal(await page.isVisible("#change"),true);
  assert.equal(await page.isEnabled("#seek"),true);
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
(async()=>{
  const browser=await chromium.launch();
  try{
    await check(browser,1110,740);
    await check(browser,815,590);
  } finally {await browser.close()}
})().catch(err=>{console.error(err);process.exitCode=1});
