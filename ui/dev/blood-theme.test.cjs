// Exercise the shipped Settings page with a fixed clock and recording IPC.
const { test, before, after } = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright-core");

const ui = name => readFileSync(path.join(__dirname, "..", name), "utf8");
const html = ui("settings.html").replace("/*__THEMES__*/", () => ui("themes.js"));
const defaults = JSON.parse(ui("defaults.json"));
const blood = '[data-act="applyTheme"][data-id="blood"]';
let browser;

before(async () => {
  browser = await chromium.launch(process.env.CHROME_PATH
    ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" });
});
after(async () => browser?.close());

async function themes(t, instant, width = 980) {
  const page = await browser.newPage({
    viewport: { width, height: 680 }, timezoneId: "America/Los_Angeles", reducedMotion: "reduce"
  });
  const errors = [];
  page.on("pageerror", err => errors.push(err.message));
  t.after(async () => { await page.close(); assert.deepEqual(errors, []); });
  page.setDefaultTimeout(3000);
  await page.clock.setFixedTime(new Date(instant));
  await page.addInitScript(() => {
    window.log = [];
    window.ipc = { postMessage: raw => log.push(JSON.parse(raw)) };
  });
  await page.route("**/*", route => route.request().isNavigationRequest()
    ? route.fulfill({ contentType: "text/html", body: html }) : route.abort());
  await page.goto("https://test.invalid/");
  await page.evaluate(defaults => {
    settings.state({ cfg: { ...defaults, theme: "midnight" }, defaults });
    settings.go("themes");
  }, defaults);
  return page;
}

for (const [instant, available] of [
  ["2026-12-31T23:59:59.999Z", false],
  ["2027-01-01T00:00:00.000Z", true],
  ["2027-01-31T23:59:59.999Z", true],
  ["2027-02-01T00:00:00.000Z", false]
]) {
  test(`Blood theme availability at ${instant} follows UTC across time zones`, async t => {
    const page = await themes(t, instant);
    assert.deepEqual(await page.evaluate(() => TREO_THEMES.filter(t => t.id === "blood").map(t => t.name)),
      available ? ["Blood"] : []);
    assert.equal(await page.locator(blood).count(), Number(available));
    assert.equal(await page.locator('[data-act="applyTheme"][data-id="midnight"]').getAttribute("aria-pressed"), "true");
    assert.deepEqual(await page.evaluate(() => log.filter(m => m.t === "set")), []);
  });
}

test("Blood fits narrow Settings and can be applied and replaced with the keyboard", async t => {
  const page = await themes(t, "2027-01-15T12:00:00Z", 780);
  const apply = page.locator(blood);
  const midnight = page.locator('[data-act="applyTheme"][data-id="midnight"]');
  assert.ok(await apply.isVisible());
  assert.ok(await page.evaluate(() => ["main", "page"].every(id => {
    const el = document.getElementById(id);
    return el.scrollWidth <= el.clientWidth;
  })));
  const background = () => page.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue("--bg").trim().toLowerCase());
  const original = await background();
  await apply.press("Enter");
  assert.equal(await apply.getAttribute("aria-pressed"), "true");
  assert.equal(await midnight.getAttribute("aria-pressed"), "false");
  assert.equal(await background(), await page.evaluate(() => TREO_THEMES.find(t => t.id === "blood").bg.toLowerCase()));
  assert.notEqual(await background(), original);
  await midnight.press("Space");
  assert.equal(await background(), original);
  assert.deepEqual(await page.evaluate(() => log.filter(m => m.t === "set")), [
    { t: "set", key: "theme", value: "blood" },
    { t: "set", key: "theme", value: "midnight" },
  ]);
});

test("the announcement opens only known actions and stays dismissed after a native refresh", async t => {
  const p = await browser.newPage({viewport:{width:280,height:640},reducedMotion:"reduce"});
  t.after(() => p.close());
  await p.clock.setFixedTime(new Date("2027-01-06T12:00:00Z"));
  await p.addInitScript(() => {window.log = []; window.ipc = {postMessage: raw => log.push(JSON.parse(raw))};});
  await p.route("**/*", r => r.fulfill({contentType:"text/html", body:ui("sidebar.html").replace("/*__THEMES__*/",()=>ui("themes.js"))}));
  await p.goto("https://test.invalid/");
  const state = {cfg:defaults,page:{path:"/"},notes:[],chats:[],pins:[],loggedIn:true};
  const update = s => p.evaluate(x => treo.render(x), s);
  await update(state);
  const notice = p.locator(".blood-notice");
  assert.equal(await notice.count(),1);
  assert.ok(await notice.evaluate(el => el.scrollWidth <= el.clientWidth && el.offsetHeight <= 76));
  await notice.getByRole("button",{name:"Try Blood"}).click();
  assert.deepEqual(await p.evaluate(()=>log.at(-1)), {t:"bloodThemes"});
  await notice.getByRole("link",{name:"Read More"}).press("Enter");
  assert.deepEqual(await p.evaluate(()=>log.at(-1)), {t:"bloodRelease"});
  await notice.getByRole("button",{name:"Dismiss Blood announcement"}).click();
  assert.deepEqual(await p.evaluate(()=>log.at(-1)), {t:"set",key:"blood_notice_dismissed",value:true});
  assert.equal(await notice.count(),0);
  await update({...state,cfg:{...defaults,blood_notice_dismissed:true,theme:"blood"}});
  assert.equal(await notice.count(),0);
  await p.clock.setFixedTime(new Date("2027-02-01T00:00:01Z"));
  await update(state);
  assert.equal(await notice.count(),0);
});

test("sound previews, opt-out and Read More are separate actions",async t=>{
  const p = await themes(t,"2027-01-10T15:00:00Z");
  for (const name of ["drop","pulse","echo"]) {
    await p.click('[data-act="bloodPreview"][data-id="'+name+'"]');
    assert.deepEqual(await p.evaluate(()=>log.at(-1)),{t:"action",action:"previewSound",sound:"blood-"+name});
  }
  await p.click('[data-act="bloodRelease"]');
  assert.deepEqual(await p.evaluate(()=>log.at(-1)),{t:"bloodRelease"});
  await p.click(blood);
  await p.evaluate(()=>settings.go("sounds"));
  const toggle = p.getByRole("switch",{name:"Blood alert sounds"});
  assert.equal(await toggle.getAttribute("aria-checked"),"true");
  await toggle.click();
  assert.deepEqual(await p.evaluate(()=>log.at(-1)),{t:"set",key:"blood_sounds",value:false});
});

test("a window crossing midnight drops Blood from the theme list on refresh",async t=>{
  const p = await themes(t,"2027-01-31T23:59:58Z");
  await p.click(blood);
  await p.clock.setFixedTime(new Date("2027-02-01T00:00:02Z"));
  await p.evaluate(defaults => settings.state({cfg:{...defaults,theme:"midnight"},defaults}),defaults);
  assert.equal(await p.locator(blood).count(),0);
  assert.equal(await p.evaluate(()=>document.documentElement.classList.contains("blood")),false);
});
