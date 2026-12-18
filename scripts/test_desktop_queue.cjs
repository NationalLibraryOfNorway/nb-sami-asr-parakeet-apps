// Exercise the real desktop page with the same native IPC boundary as the
// single-file tests. No picker, physical audio device or model is required.
const assert = require("node:assert/strict");

module.exports=async function(browser,html){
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
  const prefs={speed:1,device:"",format:"srt",skip:5,speakers:true,follow:true,remember:false,timestamps:true,confidence:true};
  await event({event:"preferences",language:"en",prefs,platform:"macos",recent:[],version:"0.4.0"});

  let source=0,files=[];
  const rows=page.locator("#queue .fileRow");
  async function selected(list,index,add=false){
    files=list;
    await event({event:"file",source:++source,index,...files[index],files,add});
    const labels=await rows.allTextContents();
    assert.equal(labels.length,files.length);
    files.forEach((file,i)=>assert.ok(labels[i].includes(file.name),"expected "+file.name+" at index "+i));
  }
  async function pick(list,add=false,index=0){
    await click(add?"#addFiles":"#choose");
    assert.deepEqual(await last(),add?{cmd:"choose",add:true}:{cmd:"choose"});
    await event({event:"offerFile",add});
    assert.deepEqual(await last(),{cmd:"acceptFile",accept:true});
    await selected(add?files.concat(list):list,index,add);
  }
  async function arrange(row,action,order,index){
    await rows.nth(row).locator(action).click();
    assert.deepEqual(await last(),{cmd:"arrange",order});
    await selected(order.map(i=>files[i]),index);
  }
  const clock=(position,playing=true,id=source)=>event({
    event:"playback",playing,position,duration:4.6253125,source:id
  });
  async function preview(index,from){
    assert.deepEqual(await last(),{cmd:"preview",index,play:true,from});
    await event({event:"preview",index,source:++source});
    await clock(from);
  }
  const a={name:"Álgu & sámi.wav",size:148054};
  const b={name:"Jaska.flac",size:5300};
  const c={name:"Loahppa.m4a",size:32000};
  await click("#import");
  await pick([b,a]);
  assert.equal(await page.isChecked("#continuous"),false);
  await arrange(0,"[data-move=down]",[1,0],1);
  await pick([c,{name:"Remove.wav",size:1}],true,1);
  await arrange(3,"[data-move=up]",[0,1,3,2],1);
  await arrange(2,"[data-remove]",[0,1,3],1);
  await rows.first().locator("[data-preview]").click();
  await preview(0,0);
  await click("#togglePlay");
  assert.equal((await last()).cmd,"pause");
  await clock(0,false);
  await click("#continuous");
  assert.equal(await page.isChecked("#continuous"),true);
  await click("#continuous");

  const first={start:.125,end:1.875,text:"Buorre beaivi!",speaker:1,confidence:[.71,1]};
  const final={...first,text:"Giitu & <beaivi>.",confidence:[.88,null,.75]};
  const lines=()=>page.locator("#text p").allTextContents();
  const current=()=>page.locator("#text .current p").allTextContents();
  const times=()=>page.locator("#text time").evaluateAll(nodes=>nodes.map(el=>el.title));
  const text=segments=>event({event:"text",segments});
  const begin=index=>event({event:"fileStart",index});
  const end=(index,duration)=>event({event:"fileEnd",index,duration});
  const saves=status=>event({event:"saveResult",status,folder:"Transcripts"});
  const starts=()=>page.evaluate(()=>sent.filter(x=>x.cmd==="start").length);

  await click("#start");
  assert.equal((await last()).cmd,"start");
  assert.equal((await last()).live,false);
  await begin(0);
  await event({event:"progress",pos:1,total:4.6253125});
  await text([{...first,text:"Buorre",partial:true}]);
  await text([first]);
  // Both durations contain five extra 16 kHz samples. Rounding each file
  // before adding them, or measuring to the last word, shifts later cues.
  await end(0,4.6253125);
  await begin(1);
  await text([]);
  await end(1,1.8753125);
  await begin(2);
  await text([{...final,text:"Giitu",partial:true}]);
  await text([final]);
  assert.equal(await page.isDisabled("#export"),true);
  await end(2,4.6253125);
  await event({event:"done"});
  assert.deepEqual(await lines(),[first.text,final.text]);
  const headings=await page.locator("#text .fileHeading").allTextContents();
  for(const file of [a,c])assert.ok(headings.some(s=>s.includes(file.name)));
  const local="00:00:00,125 – 00:00:01,875", shifted="00:00:06,626 – 00:00:08,376";
  assert.deepEqual(await times(),[local,local]);
  await clock(.5);
  assert.deepEqual(await current(),[first.text]);
  await clock(2.5);
  assert.deepEqual(await current(),[]);

  // Default output is one file per input, including a valid empty result for
  // silence. Cancelling the folder picker must leave the transcript available.
  await click("#export");
  await click('[data-format="srt"]');
  const batch=await last();
  assert.equal(batch.cmd,"saveBatch");
  assert.equal(batch.format,"srt");
  assert.equal(batch.parts.length,3);
  assert.equal(batch.parts[1].trim(),"");
  for(const [index,segment] of [[0,first],[2,final]]){
    assert.match(batch.parts[index],/^1\n00:00:00,125 --> 00:00:01,875\n/);
    assert.ok(batch.parts[index].includes(segment.text));
    assert.equal(batch.parts[index].split(" --> ").length,2);
  }
  await saves("cancel");
  assert.deepEqual(await lines(),[first.text,final.text]);
  await command("export-json");
  const separate=await last();
  assert.equal(separate.cmd,"saveBatch");
  assert.deepEqual(separate.parts.map(s=>JSON.parse(s).map(x=>[x.start,x.end,x.text])),
    [[[.125,1.875,first.text]],[],[[.125,1.875,final.text]]]);
  await saves("saved");

  // Timestamps and exports may switch between clocks without a new decode.
  // Playback always seeks into the chosen file on its original local clock.
  await click("#continuous");
  assert.deepEqual(await times(),[local,shifted]);
  await click("#timestamps");
  assert.equal(await page.locator("#text .jump").count(),0);
  await click("#timestamps");
  assert.deepEqual(await times(),[local,shifted]);
  await page.locator("#text .jump").last().click();
  await preview(2,final.start);
  await clock(.5);
  assert.deepEqual(await current(),[final.text]);
  await clock(3,true,source-1);
  assert.deepEqual(await current(),[final.text]);
  await click("#continuous");
  assert.deepEqual(await times(),[local,local]);
  assert.deepEqual(await current(),[final.text]);
  await click("#continuous");
  assert.deepEqual(await times(),[local,shifted]);
  await clock(1,false);
  for(const format of ["srt","vtt","json"]){
    await command("export-"+format);
    const out=await last();
    assert.equal(out.cmd,"save");
    assert.equal(out.format,format);
    assert.ok(!out.text.includes("confidence")&&!out.text.includes("%"));
    if(format==="json"){
      assert.deepEqual(JSON.parse(out.text).map(s=>[s.start,s.end,s.text]),
        [[.125,1.875,first.text],[6.626,8.376,final.text]]);
    }else{
      const cues=out.text.split("\n").filter(line=>line.includes(" --> "));
      const expected=["00:00:00,125 --> 00:00:01,875","00:00:06,626 --> 00:00:08,376"];
      assert.deepEqual(cues,format==="srt"?expected:expected.map(s=>s.replaceAll(",",".")));
      if(format==="vtt")assert.ok(out.text.includes("Giitu &amp; &lt;beaivi&gt;."));
    }
    await saves("saved");
  }
  assert.equal(await starts(),1);
  assert.deepEqual(await page.locator("#text b").allTextContents(),["Speaker 1","Speaker 2"]);
  assert.equal(Number(await page.getAttribute("#seek","max")),11.1259375);
  await command("export-txt");
  const combined=await last();
  assert.ok(combined.text.includes(a.name)&&combined.text.includes(c.name));
  assert.ok(combined.text.includes("[00:00:06] Speaker 2"));
  await saves("saved");

  // Seek from track three back to track one while paused. Advance into the
  // silent track only after playing through the end, and highlight no words.
  await page.evaluate(()=>{
    const slider=document.getElementById("seek");
    slider.value=1;
    slider.dispatchEvent(new Event("change"));
  });
  assert.deepEqual(await last(),{cmd:"preview",index:0,play:false,from:1});
  await event({event:"preview",source:++source,index:0});
  await clock(1,false);
  await click("#togglePlay");
  await clock(4);
  await event({event:"playback",playing:false,ended:true,source,position:4.6253125,duration:4.6253125});
  await preview(1,0);
  await clock(.5);
  assert.deepEqual(await current(),[]);
  await command("next");
  await preview(2,final.start);
  await command("restart");
  await preview(0,0);
  await clock(0,false);

  // Cancellation stops the entire queue. Keep completed files and the
  // available part of the current file, with no stale words from the last run.
  await click("#start");
  await click("#replace");
  await page.waitForFunction(()=>sent.filter(x=>x.cmd==="start").length===2);
  await begin(0);
  await text([first]);
  await end(0,4.6253125);
  await begin(1);
  await text([{start:.25,end:.875,text:"Ollu"}]);
  await command("cancelJob");
  assert.equal((await last()).cmd,"stop");
  assert.equal(await page.isDisabled("#start"),true);
  await event({event:"done"});
  assert.equal(await page.isEnabled("#start"),true);
  assert.deepEqual(await lines(),[first.text,"Ollu"]);
  assert.equal(await starts(),2);
  await command("continuous");
  await command("export-json");
  const partial=await last();
  assert.equal(partial.cmd,"saveBatch");
  assert.deepEqual(partial.parts.map(x=>JSON.parse(x)[0].text),[first.text,"Ollu"]);
  await saves("saved");
  await command("continuous");
  // Declining to replace the transcript leaves the list and results intact.
  await rows.first().locator("[data-remove]").click();
  await page.keyboard.press("Escape");
  await page.waitForFunction(()=>!document.querySelector("dialog[open]"));
  assert.deepEqual(await lines(),[first.text,"Ollu"]);
  await command("new");
  await click("#replace");
  await page.waitForFunction(()=>sent.some(x=>x.cmd==="reset"));
  await click("#import");
  await pick([a,b,c]);
  assert.equal(await page.isChecked("#continuous"),false);
  await click("#continuous");
  const grip=await rows.first().locator(".grip").boundingBox();
  const target=await rows.last().boundingBox();
  await page.mouse.move(grip.x+7,grip.y+10);
  await page.mouse.down();
  await page.mouse.move(grip.x+7,target.y+15,{steps:10});
  await page.mouse.up();
  assert.deepEqual(await last(),{cmd:"arrange",order:[1,2,0]});
  await selected([b,c,a],2);
  assert.equal(await page.isChecked("#continuous"),true);
  await arrange(2,"[data-remove]",[0,1],1);
  await rows.first().locator("[data-remove]").click();
  assert.deepEqual(await last(),{cmd:"arrange",order:[1]});
  await event({event:"file",source:++source,index:0,files:[c],...c,add:false});
  assert.equal(await page.isVisible("#continuous"),false);
  assert.equal(await page.isVisible("#change"),true);
  assert.equal(await page.isVisible("#addFiles"),true);
  await command("addFiles");
  assert.deepEqual(await last(),{cmd:"choose",add:true});
  await event({event:"offerFile",add:true});
  await selected([c,b],1,true);
  assert.equal(await page.isChecked("#continuous"),false);
  for(const language of ["en","se","nb","nn"]){
    await page.selectOption("#language",language);
    assert.ok((await page.textContent("#timingHint")).trim());
    assert.equal(await page.locator("#filePanel").evaluate(el=>el.scrollWidth>el.clientWidth),false);
  }
  assert.deepEqual(errors,[]);
  await page.close();
  console.log("Passed desktop queue, arrangement, local and continuous timing, playback, export and cancellation");
};
