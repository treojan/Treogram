// node --test ui/dev/feed.test.js
// The offline browser scenario also runs when playwright-core and Chromium are
// installed. Set CHROME_PATH to choose a specific local browser executable.
const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { readState, addRule, signals, castVote, indexVotes, decide, hash, matches, proposed, aiDisclosure } = require("../feed.js");

const fixture = name => fs.readFileSync(path.join(__dirname, "..", name), "utf8")
  .replace("/*__FEED_POLICY__*/null", JSON.stringify(require("./feed-policy.cjs")));

const post = (id, text, user = "") => ({ id: String(id), text, user, tags: signals(text) });
test("topic and account rules preserve word boundaries and normalize values", () => {
  const s = readState({ hide: ["  Art ", "ＴＲＡＶＥＬ", "#jazz", "art", {}, "red   car"], blocked: ["@Friend.name", "bad/name", "a..b"] });
  assert.deepEqual(s.hide, ["art", "travel", "#jazz", "red car"]);
  assert.deepEqual(s.blocked, ["friend.name"]);
  for (const text of ["art", "my art.", "travel #snow", "#jazz", "bright red car"]) assert.equal(decide(s, post(1, text)), "hide");
  for (const text of ["party", "cart", "arts", "jazz", "#jazzy", "red carpet"]) assert.equal(decide(s, post(1, text)), "");
  assert.equal(matches("a+b", "a+b"), true);
  assert.equal(matches("aab", "a+b"), false);
  assert.equal(matches("#旅行", "#旅行"), true);
  assert.equal(matches("今日の旅行記", "旅行"), true);
  assert.equal(decide(s, post(2, "caption", "friend.name")), "blocked");
  assert.equal(decide(s, post(2, "caption", "friend.names")), "");
  assert.equal(addRule(s, "more", "art"), true);
  assert.equal(decide(s, post(3, "art")), "match");
  assert.ok(!s.hide.includes("art"));
});

test("likes favor matching accounts and topics, dislikes allow occasional exceptions, feedback is reversible", () => {
  const s = readState();
  const source = post(1, "#gardening", "creator");
  castVote(s, source, 1);
  assert.equal(decide(s, source), "liked");
  assert.equal(decide(s, post(2, "#gardening", "artist")), "match");
  assert.equal(decide(s, post(4, "spring gardening ideas", "artist")), "match");
  assert.equal(decide(s, post(3, "else", "creator")), "match");
  const others = Array.from({length: 1000}, (_, i) => post(i + 10, "skateboarding"));
  const strong = others.filter(p => decide(s, p) === "other").length;
  assert.ok(strong > 590 && strong < 720, String(strong));
  s.variety = 65;
  const balanced = others.filter(p => decide(s, p) === "other").length;
  assert.ok(balanced > 290 && balanced < 420, String(balanced));
  s.variety = 100;
  assert.ok(others.every(p => decide(s, p) === ""));
  castVote(s, source, -1);
  assert.equal(s.votes.length, 1);
  assert.equal(decide(s, source), "disliked");
  const similar = others.map(p => post(p.id, "#gardening"));
  const count = similar.filter(p => decide(s, p) === "less").length;
  assert.ok(count > 830 && count < 960, String(count));
  const reload = readState(JSON.parse(JSON.stringify(s)));
  assert.deepEqual(similar.map(p => decide(s, p)), similar.map(p => decide(reload, p)));
  castVote(s, source, -1);
  assert.equal(s.votes.length, 0);
  assert.equal(decide(s, source), "");
});

test("indexed votes preserve recency, whole words, phrase matching and creator priority", () => {
  const s = readState({ votes: [
    {id:"a", dir:-1, user:"a", tags:["#clouds","blue sky","旅行"]},
    {id:"b", dir:1, user:"b", tags:["#rain","sun","sky"]},
  ], variety:100 });
  const index = indexVotes(s);
  const rank = (text, user) => decide(s, post("test", text, user), index);
  const negative = hash("less:test") % 10 ? "less" : "";
  assert.equal(rank("clouds sun sun"), negative);
  assert.equal(rank("clouds sun sky"), "match");
  assert.equal(rank("rainy sunny"), "");
  assert.equal(rank("blue sky and clouds"), negative);
  assert.equal(rank("今日の旅行記"), negative);
  assert.equal(rank("clouds 今日の旅行記", "b"), "match");
  assert.equal(rank("rain sun sky", "a"), negative);
  assert.equal(rank(""), "");
});

test("hard blocks beat all feedback, and pausing filters restores original content", () => {
  const s = readState({ hide: ["music"], blocked: ["group"], ads: true, suggestions: true });
  const p = post(1, "#music", "group");
  castVote(s, p, 1);
  assert.equal(decide(s, p), "blocked");
  s.blocked = [];
  assert.equal(decide(s, p), "hide");
  s.hide = [];
  p.ad = true;
  assert.equal(decide(s, p), "ad");
  p.ad = false;
  p.suggestion = true;
  assert.equal(decide(s, p), "suggestion");
  s.enabled = false;
  assert.equal(decide(s, p), "");
});

test("untrusted storage and AI proposals are bounded, never override existing rules, never apply on receipt", () => {
  const s = readState({ hide: ["birds"], votes: [null, {}, { id: "1", dir: 999 }], more: [null, "a".repeat(49), "@x"] });
  assert.equal(s.votes.length, 0);
  assert.equal(s.more.length, 0);
  const edits = proposed(s, { more: ["birdS", "cooking", "TOOLS", "CooKing", "@person"], hide: ["tools"], less: ["  snow  "] });
  assert.deepEqual(edits, [{kind:"hide", topic:"tools"}, {kind:"less", topic:"snow"}, {kind:"more", topic:"cooking"}]);
  assert.deepEqual(s, readState({ hide: ["birds"] }));
  assert.equal(proposed(s, { hide: Array.from({length:1000}, (_,i) => String(i)) }).length, 12);
  const confidential = "this caption is not retained #trees";
  for (let i = 0; i < 102; i++) castVote(s, post(hash(String(i)), confidential, "user"), 1);
  assert.equal(s.votes.length, 100);
  assert.deepEqual(s.votes[0].tags, ["#trees"]);
  assert.equal(JSON.stringify(s).includes(confidential), false);
});

let chromium;
try { ({ chromium } = require("playwright-core")); } catch (_) {}

test("AI content modes use explicit disclosures, preserve hard blocks and leave unknowns unclassified", () => {
  for (const label of ["AI info", "AI-generated content", "Made with AI", "Created with AI",
    "A new landscape. #AIgenerated", "This image was generated by AI.", "Sketch. AI–generated art."]) {
    assert.equal(aiDisclosure(label), true, label);
  }
  for (const text of ["", "#AI", "What is AI?", "Is this AI-generated?", "Not made with AI", "AI info about cameras",
    "No AI", "Reviewing AI generated content", "#aiartist", "Created using a camera", "A Midjourney tutorial"]) {
    assert.equal(aiDisclosure(text), false, text);
  }
  const disclosed = { ...post(1, "portrait", "sam"), ai:true };
  const unknown = post(2, "a quiet day");
  const s = readState({ ai:"invalid" });
  assert.equal(s.ai, "mixed");
  assert.equal(decide(s, disclosed), "");
  assert.equal(decide(s, unknown), "");
  s.ai = "human";
  assert.equal(decide(s, disclosed), "ai");
  assert.equal(decide(s, unknown), "");
  s.ai = "only";
  assert.equal(decide(s, disclosed), "");
  assert.equal(decide(s, unknown), "unmarked");
  s.ai = "more";
  assert.equal(decide(s, disclosed), "match");
  const sample = Array.from({length:1000}, (_, id) => String(id));
  const folded = sample.filter(id => decide(s, { ...unknown, id }) === "unmarked").length;
  assert.ok(folded > 600 && folded < 740, String(folded));
  s.ai = "less";
  const reduced = sample.filter(id => decide(s, { ...disclosed, id }) === "ai").length;
  assert.ok(reduced > 730 && reduced < 870, String(reduced));
  s.blocked = ["sam"];
  assert.equal(decide(s, disclosed), "blocked");
  s.enabled = false;
  assert.equal(decide(s, disclosed), "");
});

test("offline AI filter handles changing Instagram labels, creator disclosures, reload and pause", {
  skip: chromium ? false : "Install playwright-core to run the Chromium test",
}, async t => {
  const browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 540, height: 720 } });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  const html = '<!doctype html><main>' +
    '<article id="marked"><a href="/p/AA/">First</a><button aria-label="AI info"></button></article>' +
    '<article id="caption"><a href="/p/BB/">Second</a><span>Landscape #AIgenerated</span></article>' +
    '<article id="natural"><a href="/p/CC/">Third</a><span>News about AI</span><span hidden>AI info</span><span role="comment">#aiart</span></article></main>';
  await page.route("**/*", route => route.fulfill({ contentType: "text/html", body: html }));
  await page.addInitScript({ content: "window.__TREO_ROLE='main';window.__TREO_DEBUG=true;\n" +
    ["enhance.js", "feed.js"].map(fixture).join("\n") });
  await page.goto("http://127.0.0.1/");
  await page.evaluate(() => window.__treoFeed.open());
  const dialog = page.locator("treo-feed dialog[open]");
  const mode = dialog.getByRole("combobox", {name:"AI content"});
  const hidden = () => page.locator("article[data-treo-filtered]").evaluateAll(rows => rows.map(row => row.id));
  assert.equal(await mode.inputValue(), "mixed");
  await mode.selectOption({label:"Human only"});
  assert.deepEqual(await hidden(), ["marked", "caption"]);
  await page.reload();
  await page.locator("#marked[data-treo-filtered]").waitFor({state:"attached"});
  await page.evaluate(() => window.__treoFeed.open());
  assert.equal(await mode.inputValue(), "human");
  await mode.selectOption({label:"AI only"});
  assert.deepEqual(await hidden(), ["natural"]);
  await page.evaluate(() => document.querySelector("#marked button").setAttribute("aria-label","More options"));
  await page.locator("#marked[data-treo-filtered]").waitFor({state:"attached"});
  const enabled = dialog.getByRole("checkbox", {name:"Apply my filters and feedback"});
  await enabled.uncheck();
  assert.deepEqual(await hidden(), []);
  await enabled.check();
  assert.deepEqual(await hidden(), ["marked", "natural"]);
  await mode.selectOption({label:"AI + human"});
  assert.deepEqual(await hidden(), []);
  assert.deepEqual(errors, []);
});

test("offline Instagram fixture covers SPA routes, filtering, downloads, modal review, undo and account blocks", {
  skip: chromium ? false : "Install playwright-core to run the Chromium test",
}, async t => {
  const browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 860, height: 720 } });
  page.setDefaultTimeout(3000);
  const errors = [];
  page.on("pageerror", e => errors.push(e.message));
  const article = (user, key, caption) => '<article id="' + key + '"><header><a href="/' + user + '/">' + user +
    '</a></header><div><img alt="Photo by ' + user + ' on June 1"><a href="/p/' + key + '/"><time>today</time></a></div><span>' +
    caption + '</span></article>';
  const html = '<!doctype html><style>article{width:420px;margin:10px auto}img{display:block;width:100%;height:60px;background:#eee}</style>' +
    '<main>' + article("sara", "air", "New #skates") + article("harry", "rocks", "Out in the hills #climbing") +
    article("traveler", "time", "Ribbons #skates") + '<div role="dialog">' + article("sara", "private", "dialog") +
    '</div></main>';
  await page.route("**/*", route => route.fulfill({ contentType: "text/html", body: html }));
  await page.addInitScript({ content: "window.__TREO_ROLE='main';window.__TREO_DEBUG=true;window.__treoSavePost=n=>window.saved=n.id;\n" +
    ["enhance.js", "feed.js", "feed.js"].map(fixture).join("\n") });
  await page.goto("http://127.0.0.1/");
  const card = id => page.locator("#" + id + " treo-feed");
  const control = (scope, name) => scope.getByRole("button", { name, exact: true });
  const dialog = page.locator("treo-feed dialog[open]");
  await card("air").waitFor();
  assert.equal(await card("private").count(), 0);
  assert.equal(await card("air").count(), 1);
  await control(card("air"), "Download media").click();
  assert.equal(await page.evaluate(() => window.saved), "air");
  await control(card("air"), "Super like").click();
  await card("time").locator(".hit").waitFor();
  await control(card("air"), "Super dislike").click();
  await page.locator("#air[data-treo-filtered] img").waitFor({ state:"hidden" });
  await control(card("air"), "Undo").click();
  await control(card("air"), "Tune feed").click();
  await control(dialog, "Block @sara").click();
  await page.locator("#air[data-treo-filtered]").waitFor({ state: "attached" });
  assert.equal(await control(card("air"), "Show once").count(), 0);
  await page.reload();
  await control(card("air"), "Manage filters").click();
  await control(dialog, "Remove @sara").click();
  await dialog.getByRole("textbox").fill("climbing");
  await dialog.getByRole("textbox").press("Enter");
  await page.keyboard.press("Escape");
  await page.locator("#rocks[data-treo-filtered]").waitFor({ state: "attached" });
  await control(card("rocks"), "Show once").click();
  await page.locator("#rocks:not([data-treo-filtered])").waitFor();
  await page.evaluate(() => window.__treoFeed.review({ hide: ["skates", "unwanted"] }));
  await control(dialog, "Cancel").click();
  assert.deepEqual(await page.evaluate(() => window.__treoFeed.topics().hide), ["climbing"]);
  await page.evaluate(() => window.__treoFeed.review({ hide: ["skates", "unwanted"] }));
  await dialog.getByRole("checkbox", {name:"unwanted"}).uncheck();
  await control(dialog, "Apply selected").click();
  assert.deepEqual(await page.evaluate(() => window.__treoFeed.topics().hide), ["climbing", "skates"]);
  await page.locator("#air[data-treo-filtered]").waitFor({state:"attached"});
  await page.evaluate(() => { document.querySelector("#air span").textContent = "new caption"; });
  await page.locator("#air:not([data-treo-filtered])").waitFor();
  await page.evaluate(() => history.pushState({}, "", "/direct/inbox/"));
  await page.locator("article treo-feed").first().waitFor({ state:"detached" });
  assert.equal(await page.locator("[data-treo-filtered]").count(), 0);
  await page.evaluate(() => {
    history.pushState({}, "", "/explore/");
    document.querySelector("main").innerHTML = '<a id="tile" href="/p/A/"><img alt="Some #skates"></a>';
  });
  await page.locator("#tile[data-treo-filtered]").waitFor({state:"attached"});
  await control(card("tile"), "Show").click();
  assert.equal(new URL(page.url()).pathname, "/explore/");
  await page.evaluate(() => {
    history.pushState({}, "", "/reels/");
    document.querySelector("main").innerHTML = '<div id="clip"><video></video><a href="/creator/">creator</a><span>#skates</span></div>';
  });
  await page.locator("#clip[data-treo-filtered]").waitFor({state:"attached"});
  await page.evaluate(() => window.__treoFeed.clear());
  await control(page.locator('treo-feed[data-float="reel"]'), "Super like").waitFor();
  await page.evaluate(() => {
    history.pushState({}, "", "/");
    document.querySelector("main").innerHTML = '<article id="ad"><a href="/seller/">seller</a><span aria-label="Sponsored"></span></article>';
    window.__treoFeed.open();
  });
  await dialog.getByRole("checkbox", {name:"Hide sponsored posts"}).check();
  await page.locator("#ad[data-treo-filtered]").waitFor({state:"attached"});
  await dialog.getByRole("checkbox", {name:"Apply my filters and feedback"}).uncheck();
  await page.locator("#ad:not([data-treo-filtered])").waitFor();
  await dialog.getByRole("checkbox", {name:"Show controls on posts"}).uncheck();
  await card("ad").waitFor({state:"detached"});
  await control(dialog, "Done").click();
  assert.deepEqual(errors, []);
});
