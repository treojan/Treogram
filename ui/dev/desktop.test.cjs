// Exercise the desktop pages with a recording IPC bridge. No live Instagram, Meta or AI access.
const { test, before, after } = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright-core");
const ui = name => readFileSync(path.join(__dirname, "..", name), "utf8");

let browser;
before(async () => {
  browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel:"chrome" });
});
after(async () => browser?.close());

async function fixture(t, name, width = 340, transform = html => html) {
  const p = await browser.newPage({viewport:{width,height:680}});
  const errors = [];
  p.on("pageerror", e => errors.push(e.message));
  p.setDefaultTimeout(3000);
  t.after(async () => { await p.close(); assert.deepEqual(errors, []); });
  await p.addInitScript(() => {
    window.log = [];
    window.ipc = {postMessage: msg => log.push(JSON.parse(msg))};
  });
  const html = name ? ui(name+".html").replace("/*__THEMES__*/", ui("themes.js")) : "<!doctype html><main></main>";
  if (!name) {
    const scripts = ["themes","instagram","enhance","media","feed"].map(n => ui(n+".js"));
    await p.addInitScript({content:"window.__TREO_ROLE='main';\n" + scripts.join("\n;\n")});
  }
  await p.route("**/*", route => route.fulfill({body:transform(html),contentType:"text/html"}));
  await p.goto(name ? "https://test.invalid/" : "https://www.instagram.com/");
  return p;
}
const state = {
  cfg:{sidebar_width:340,sidebar_side:"left",mode:"all",show_previews:false,alert_history:true},
  page:{path:"/"},notes:[],pins:[],chats:[{name:"Jay",preview:"Hi",unread:true}],
  activity:[
    {kind:"message",name:"Jay",ts:Date.now(),body:"private alert text",priority:true},
    {kind:"missed",name:"Bea",ts:Date.now()-60000,status:"Quiet hours"},
  ],
  loggedIn:true,profile:"/me/",theme:"dark"
};
const last = p => p.evaluate(() => log.at(-1));

test("uninstall confirmation allows cancellation and keeps user data by default", async t => {
  const p = await fixture(t,"../installer/ui/setup",880, html => html.replace("/*__INIT__*/null",
    JSON.stringify({mode:"uninstall",dir:"C:\\Programs\\Treogram",version:"0.2.0"})));
  await p.waitForFunction(() => log.some(m => m.t === "shown"));
  assert.equal(await p.locator("#launch").count(),0);
  await p.keyboard.press("Enter");
  await p.click("#cancel");
  assert.equal((await last(p)).t,"close");
  await p.click("#un");
  await p.waitForFunction(() => log.some(m => m.t === "uninstall"));
  assert.deepEqual(await last(p),{t:"uninstall",wipe:false});
  await p.evaluate(() => window.setup.finish(true));
  await p.click("#p-done.on #dClose");
  assert.equal((await last(p)).t,"close");
});

test("drag uses screen coordinates, supports both sides, clamps, resets and cancels", async t => {
  const p = await fixture(t,"sidebar");
  for (const side of ["left","right"]) {
    const cfg = {...state.cfg,sidebar_side:side};
    await p.evaluate(s => treo.render(s),{...state,cfg});
    const x = side === "right" ? 2 : 337, dir = side === "right" ? 1 : -1;
    await p.mouse.move(x,240);
    await p.mouse.down();
    await p.mouse.move(x+dir*40,240,{steps:4});
    await p.mouse.up();
    assert.deepEqual(await last(p),{t:"resizeSidebar",width:300,done:true});
    await p.locator("#splitter").press("End");
    assert.equal((await last(p)).width,560);
    await p.locator("#splitter").press("Enter");
    assert.equal((await last(p)).width,340);
    await p.mouse.move(x,240);
    await p.mouse.down();
    await p.mouse.move(x+dir*200,240);
    await p.keyboard.press("Escape");
    await p.mouse.up();
    assert.equal((await last(p)).width,340);
  }
});

test("sidebar hides private alert previews, filters calls, mutes by sender and routes tools", async t => {
  const p = await fixture(t,"sidebar",280);
  await p.evaluate(s => treo.render(s), state);
  assert.equal(await p.locator(".pins").count(),0);
  await p.click('[data-cmd="alerts"]');
  assert.equal(await p.locator(".act").count(),2);
  assert.equal(await p.getByText("private alert text").count(),0);
  await p.click('[data-id="calls"]');
  assert.match(await p.locator(".act").innerText(), /Quiet hours/);
  await p.click(".act",{button:"right"});
  await p.getByText("Mute alerts").click();
  assert.deepEqual(await last(p),{t:"set",key:"muted_chats",value:["Bea"]});
  await p.click(".act");
  assert.equal((await last(p)).name,"Bea");
  await p.click(".feed-link");
  assert.deepEqual(await last(p),{t:"action",id:"feed"});
  await p.click(".tools");
  await p.click('[data-cmd="agents"]');
  assert.deepEqual(await last(p),{t:"action",id:"agents"});
  await p.evaluate(s => treo.render({...s,cfg:{...s.cfg,sidebar_mode:"compact"}}),state);
  assert.equal(await p.locator("#splitter").isVisible(),false);
  await p.click('[data-cmd="alerts"]');
  assert.deepEqual(await last(p),{t:"action",id:"alerts"});
});

test("model selection, feed review, Meta and note drafts require separate user actions", async t => {
  const p = await fixture(t,"settings",980);
  await p.evaluate(() => {
    settings.state({cfg:{...DEF},defaults:DEF});
    settings.go("agents");
  });
  const result = reply => p.evaluate(r => settings.result(r),reply);
  const action = name => p.click('[data-act="'+name+'"]');
  await action("agentModels");
  assert.deepEqual(await last(p),{t:"integration",op:"models"});
  await result({op:"models", data:["small","medium"]});
  await p.selectOption('[data-fk="agentModel"]',"medium");
  await p.fill('[data-fk="agentPrompt"]',"More mountain photos");
  await action("agentRun");
  const request = {t:"integration",op:"curate",model:"medium",input:"More mountain photos"};
  assert.deepEqual(await last(p),request);
  const topics = {more:["hiking","<img src=x>"],less:[],hide:[]};
  await result({op:"curate",data:topics});
  assert.deepEqual(await last(p),request);
  assert.equal(await p.locator(".agent img").count(),0);
  await action("agentReview");
  assert.deepEqual(await last(p),{t:"reviewFeed",topics});
  await p.fill('[data-fk="metaToken"]',"mock-user-token");
  await action("metaLoad");
  assert.equal((await last(p)).token,"mock-user-token");
  assert.equal(await p.locator('[data-fk="metaToken"]').inputValue(),"");
  await result({op:"meta",data:{username:"test",posts:[{kind:"IMAGE",caption:"Sample",path:"/p/123/"}]}});
  await action("metaCaption");
  assert.equal(await p.locator('[data-fk="agentPrompt"]').inputValue(),"Sample");
  assert.equal((await last(p)).op,"meta");
  await p.click('[data-id="note"]');
  await p.fill('[data-fk="agentPrompt"]',"A greeting");
  await action("agentRun");
  await result({op:"note",data:"Hello!"});
  await p.fill('[data-fk="agentDraft"]',"Hi everyone");
  await action("agentNote");
  assert.deepEqual(await last(p),{t:"noteDraft",text:"Hi everyone"});
  assert.equal(await p.evaluate(() => JSON.stringify(S).includes("mock-user-token")),false);
});

test("all visible page scripts initialize together at document start", async t => {
  const p = await fixture(t,null,960);
  await p.waitForFunction(() => window.__treoFeed && window.__treoSavePost && window.__treoPalette && window.__treoNotes);
  await p.keyboard.press("Control+k");
  await p.waitForFunction(() => window.log.some(m => m.id === "palette"));
  await p.evaluate(() => window.__treoPalette.update([{kind:"action",value:"agents",title:"AI tools and Meta"}]));
  await p.keyboard.type("AI tools");
  await p.keyboard.press("Enter");
  await p.waitForFunction(() => window.log.some(m => m.type === "palette" && m.pick.value === "agents"));
});

test("notifications distinguish regular conversation from calls", async t => {
  const p = await fixture(t,null,960);
  const rows = await p.evaluate(() => {
    for (const body of ["I’m calling you later","I missed a call yesterday","Missed video call","Incoming video call"]) {
      new Notification("Jo", {body});
    }
    return log.filter(m => m.type === "notify");
  });
  assert.deepEqual(rows.map(m => m.kind),["message","message","missed","call"]);
  assert.equal(rows[3].video,true);
});

test("corner alerts preserve calls under overflow and ignore stale timeouts", async t => {
  const p = await fixture(t,"popup");
  await p.evaluate(() => {
    pop.add({id:"call",kind:"call",name:"May",sub:"Incoming call",sticky:true,reduced:true});
    for (let i=0;i<5;i++) pop.add({id:String(i),kind:"message",name:"Sam",ms:6000,reduced:true});
    pop.add({id:"4",kind:"message",name:"Sam",body:"first",ms:40,reduced:true});
    pop.add({id:"4",kind:"message",name:"Sam",body:"second",ms:5000,reduced:true});
  });
  await p.waitForTimeout(250);
  assert.equal(await p.locator(".card").count(),4);
  assert.equal(await p.locator(".msg").textContent(),"second");
  await p.locator(".card.call .btn.no").click();
  assert.ok(await p.evaluate(() => log.some(m => m.t === "dismiss" && m.id === "call")));
});
