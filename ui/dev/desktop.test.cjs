// Exercise the desktop pages with a recording IPC bridge. No live Instagram, Meta or AI access.
const { test, before, after } = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright-core");
const ui = name => readFileSync(path.join(__dirname, "..", name), "utf8")
  .replace("/*__FEED_POLICY__*/null", JSON.stringify(require("./feed-policy.cjs")));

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

test("phone handoff requests the current chat and clears the QR on navigation", async t => {
  const p = await fixture(t,"sidebar",280);
  const page = {path:"/direct/t/987/",chat:"Jay",isThread:true};
  const code = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";
  await p.evaluate(s => treo.render(s),{...state,page});
  await p.getByRole("button",{name:"Open on phone"}).click();
  assert.deepEqual(await last(p),{t:"phoneChat",path:page.path});
  const show = () => p.evaluate(({page, code}) => treo.phoneChat(page.path, "https://www.instagram.com"+page.path, code), {page,code});
  await show();
  const img = p.locator(".phone-transfer img");
  await img.waitFor();
  assert.equal(await img.getAttribute("src"), code);
  assert.ok(await p.locator("#pop").evaluate(n => n.scrollWidth <= n.clientWidth));
  await p.evaluate(s => treo.render(s),{...state,page:{...page,path:"/direct/t/988/"}});
  await show();
  assert.equal(await img.count(),0);
  await p.evaluate(s => treo.render(s),state);
  assert.equal(await p.locator('[data-cmd="phoneChat"]').count(),0);
});

test("Reel actions track the current video and regroup with playback on home", async t => {
  const p = await browser.newPage({viewport:{width:850,height:680}});
  const errors = [];
  p.on("pageerror", e => errors.push(e.message));
  p.setDefaultTimeout(4000);
  t.after(async () => { await p.close(); assert.deepEqual(errors, []); });
  await p.addInitScript({content:"const original=Element.prototype.attachShadow;Element.prototype.attachShadow=function(){return original.call(this,{mode:'open'})};"+
    "window.__TREO_ROLE='main';window.__TREO_DEBUG=true;window.__treoSavePost=n=>window.selected=n.id;\n"+
    ["enhance","feed"].map(n=>ui(n+".js")).join("\n;\n")});
  const clip = n => `<section role="listitem"><div class="crop"><video muted id="v${n}"></video></div><a href="/reel/post${n}/">Creator ${n}</a></section>`;
  const html = `<!doctype html><style>
    body{margin:0;background:#101015;color:white;font:15px system-ui}section,article{position:relative;width:368px;margin:auto}
    section{height:680px;transform:translateZ(0);overflow:hidden}
    .crop{overflow:hidden}video{width:100%;height:650px;display:block;border-radius:12px;background:linear-gradient(155deg,#523858,#294764 57%,#162338)}
    a{color:white;position:absolute;left:20px;bottom:56px}article video{height:480px}
    </style><div class="scroller" style="overflow-y:auto;height:680px">${clip(1)}${clip(2)}</div>`;
  await p.route("**/*",r=>r.fulfill({contentType:"text/html",body:html}));
  await p.goto("http://127.0.0.1/reel/post1/");
  const rail = p.locator("html > treo-feed[data-float=reel]:not([data-away])");
  const click = (group,name) => group.getByRole("button",{name,exact:true}).click();
  await rail.waitFor();
  assert.deepEqual(await rail.locator("button").allTextContents(),["Super like","Super dislike","Download","Your feed"]);
  const r = await rail.boundingBox(), v = await p.locator("#v1").boundingBox();
  assert.ok(r.x > v.x+v.width && r.height > r.width);
  if (process.env.TREO_SHOTS) await p.screenshot({animations:"disabled",path:path.join(process.env.TREO_SHOTS,"rail.png")});
  await click(rail,"Super like");
  assert.equal(await rail.locator(".up").getAttribute("aria-pressed"),"true");
  await p.evaluate(() => {
    document.querySelector(".scroller").scrollTop = 680;
    history.replaceState({},"","/reels/post2/");
  });
  await rail.locator('.up[aria-pressed="false"]').waitFor();
  await click(rail,"Download media");
  assert.equal(await p.evaluate(()=>window.selected),"v2");
  await click(rail,"Tune feed");
  await p.getByRole("combobox",{name:"AI content"}).waitFor();
  await p.keyboard.press("Escape");
  await click(rail,"Super dislike");
  await p.getByRole("button",{name:"Undo",exact:true}).click();
  await p.setViewportSize({width:375,height:512});
  await rail.waitFor();
  await p.waitForFunction(() => {
    const rect = document.querySelector('html > treo-feed[data-float=reel]:not([data-away])')?.getBoundingClientRect();
    return rect && rect.right <= innerWidth && rect.bottom <= innerHeight;
  });
  const small = await rail.boundingBox();
  assert.ok(small.x >= 0 && small.x + small.width <= 375 && small.y + small.height <= 512);
  await p.evaluate(() => {
    history.pushState({},"","/");
    document.body.innerHTML='<article><video muted id="home"></video><a href="/p/xx/">Creator 3</a></article>';
  });
  await p.locator("article treo-feed").waitFor();
  await p.locator("#home").hover();
  const bar = p.locator(".vbar.on");
  await bar.locator(".vtools treo-feed").waitFor();
  if (process.env.TREO_SHOTS) await p.screenshot({animations:"disabled",path:path.join(process.env.TREO_SHOTS,"player.png")});
  await click(bar,"Download media");
  assert.equal(await p.evaluate(()=>window.selected),"home");
  await click(bar,"Super like");
  await bar.locator('.up[aria-pressed="true"]').waitFor();
  await p.mouse.move(1,500);
  await p.locator('article treo-feed .up[aria-pressed="true"]').waitFor();
  assert.equal(await rail.count(),0);
});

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

test("every Settings category renders from the shipped defaults", async t => {
  const p = await fixture(t,"settings",980);
  const defaults = JSON.parse(ui("defaults.json"));
  const actions = JSON.parse(ui("actions.json"));
  const categories = await p.evaluate(({defaults,actions}) => {
    settings.state({cfg:structuredClone(defaults),defaults,actions,version:"0.2.0",
      profiles:[{id:"default",name:"Main account"}],activeProfile:"default",
      stats:{gpu:true,app:2,uptime:1},privacy:[{name:"Settings",path:"config.json",bytes:42}]});
    return CATS.map(c => [c.id,renderCat(c.id,true).length]);
  },{defaults,actions});
  assert.ok(categories.length >= 14);
  assert.ok(categories.every(([,len]) => len > 50));
  await p.evaluate(() => settings.go("updates"));
  await p.click('[data-act="openReleases"]');
  assert.equal((await last(p)).action,"openReleases");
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
