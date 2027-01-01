// node --test ui/dev/notes.test.cjs (playwright-core and Chrome, or CHROME_PATH).
// Completely intercepted fixtures. No account, cookies, online media or live posts.
const { test, before, after } = require("node:test");
const assert = require("node:assert/strict");
const { readFileSync } = require("node:fs");
const path = require("node:path");
const { chromium } = require("playwright-core");

const ui = (name) => readFileSync(path.join(__dirname, "..", name), "utf8");
const inbox = `<!doctype html><meta charset="utf-8">
  <ul>
    <li><button id="mine"><div id="thought">Share a thought…</div><span>Your note</span></button></li>
    <li><button id="friend"><div>New note</div><span>June</span></button></li>
  </ul>
  <script>
    window.shares = 0;
    window.opens = 0;
    document.querySelector("#friend").onclick = () => window.viewed = true;
    document.querySelector("#mine").onclick = () => {
      window.opens++;
      const form = document.createElement("section");
      form.setAttribute("role", "dialog");
      form.innerHTML = '<button id="cancel">Close</button><textarea placeholder="What’s new?"></textarea>' +
        '<button id="audience">Shared with Close Friends</button><button id="share">Share</button>';
      form.querySelector("#cancel").onclick = () => form.remove();
      form.querySelector("#share").onclick = () => {
        window.shares++;
        document.querySelector("#thought").textContent = form.querySelector("textarea").value;
        form.remove();
      };
      document.body.appendChild(form);
    };
  </script>`;

let browser;
before(async () => {
  browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" });
});
after(async () => { await browser?.close(); });

async function fixture(t, sidebar = false) {
  const p = await browser.newPage({ viewport: { width: sidebar ? 310 : 900, height: 720 } });
  const errors = [];
  t.after(async () => { await p.close(); assert.deepEqual(errors, []); });
  p.on("pageerror", (e) => errors.push(e.message));
  p.on("console", (m) => { if (m.text().includes("[treogram]")) errors.push(m.text()); });
  p.setDefaultTimeout(4000);
  await p.route("**/*", (r) => r.request().isNavigationRequest()
    ? r.fulfill({ contentType: "text/html", body: sidebar ? ui("sidebar.html") : inbox }) : r.abort());
  await p.addInitScript(() => {
    window.__TREO_ROLE = "main";
    window.messages = [];
    window.ipc = { postMessage: (s) => window.messages.push(JSON.parse(s)) };
  });
  await p.goto("http://localhost/direct/inbox/");
  if (sidebar) {
    await p.evaluate(() => window.treo.render({ cfg: {}, loggedIn: true, notes: [{ name: "June", text: "Hi" }] }));
  } else {
    await p.addScriptTag({ content: ui("instagram.js") });
    await p.addScriptTag({ content: ui("enhance.js") });
  }
  return p;
}

async function edit(p, cmd) {
  await p.evaluate((c) => window.__treoNoteEdit(c), cmd);
  const reply = await p.waitForFunction((i) => window.messages.find((m) => m.type === "noteEdit" && m.request === i), cmd.request);
  return reply.jsonValue();
}

test("editor reads the real audience, guards changed visibility and confirms a matching posted note", async (t) => {
  const p = await fixture(t);
  const ready = await edit(p, { op: "open", request: 1 });
  assert.equal(ready.audience, "Shared with Close Friends");
  const cmd = { op: "share", text: "🌷".repeat(60), audience: ready.audience, song: "" };
  await p.locator("#audience").evaluate((b) => { b.innerText = "Shared with Friends"; });
  assert.match((await edit(p, { ...cmd, request: 2 })).error, /audience/i);
  assert.equal(await p.evaluate(() => window.shares), 0);
  const result = await edit(p, { ...cmd, audience: "Shared with Friends", request: 3 });
  assert.equal(result.shared, true);
  assert.equal(await p.locator("#thought").innerText(), cmd.text);
  assert.equal(await p.evaluate(() => window.shares), 1);
});

test("an editor disappearing without a matching note is not proof of a successful post", async (t) => {
  const p = await fixture(t);
  await edit(p, { op: "open", request: 1 });
  await p.clock.install();
  await p.evaluate(() => {
    document.querySelector("#share").onclick = () => document.querySelector('[role=dialog]').remove();
    window.__treoNoteEdit({ op: "share", request: 2, text: "Test", audience: "Shared with Close Friends", song: "" });
  });
  await p.clock.runFor(9200);
  const result = await p.evaluate(() => messages.find((m) => m.request === 2));
  assert.match(result.error, /confirm sharing/);
  assert.equal(result.shared, undefined);
});

test("the picker refuses rows reused for another result and leaves the editor open", async (t) => {
  const p = await fixture(t);
  await edit(p, { op: "open", request: 1 });
  await p.evaluate(() => {
    const add = document.createElement("button");
    add.textContent = "Add song";
    document.querySelector('[role="dialog"]').append(add);
    add.onclick = () => {
      const picker = document.createElement("aside");
      picker.setAttribute("role", "dialog");
      picker.innerHTML = '<input placeholder="Search music">' +
        '<button id="choice" style="height:60px"><img><div>Fixture</div><div>Example · 0:15</div></button>';
      picker.onkeydown = (e) => { if (e.key === "Escape") picker.remove(); };
      document.body.append(picker);
    };
  });
  const results = await edit(p, { op: "search", request: 2, q: "" });
  assert.equal(results.songs[0].title, "Fixture");
  await p.locator("#choice").evaluate((b) => { b.innerText = "Different"; });
  assert.match((await edit(p, { op: "pick", i: 0, request: 3 })).error, /changed/);
  const editor = await edit(p, { op: "closePicker", request: 4 });
  assert.equal(editor.open, true);
  assert.equal(editor.song, null);
});

test("opening and leaving the inbox never double-clicks, plays other audio or skips initialization", async (t) => {
  const p = await fixture(t);
  assert.equal(await p.evaluate(() => window.messages.find((m) => m.type === "notes").items[1].text), "New note");
  await p.evaluate(() => {
    window.voiceActions = 0;
    const voice = document.createElement("audio");
    voice.src = "/unrelated";
    voice.play = voice.pause = () => window.voiceActions++;
    document.body.appendChild(voice);
    window.__treoOpenNote("June");
    window.__treoCloseNote();
    window.__treoNotes();
  });
  await p.waitForFunction(() => document.activeElement?.tagName === "TEXTAREA");
  await p.evaluate(() => history.pushState({}, "", "/direct/t/123/"));
  await p.waitForTimeout(1300);
  assert.deepEqual(await p.evaluate(() => [window.viewed, window.opens, window.voiceActions]), [true, 1, 0]);
});

test("sidebar protects drafts, counts Unicode, ignores stale responses and requires intentional sharing", async (t) => {
  const p = await fixture(t, true);
  await p.locator(".note:not(.you)").click();
  assert.equal(await p.evaluate(() => window.messages.at(-1).t), "openNote");
  await p.locator(".note.you").click();
  const request = await p.evaluate(() => window.messages.at(-1).request);
  await p.locator("#noteText").fill("🌷".repeat(59));
  await p.locator(".nquick button").nth(1).click();
  assert.equal(await p.locator("#noteCount").innerText(), "60/60");
  await p.evaluate((i) => window.treo.noteEdit({ request: i, ready: true, open: true, audience: "" }), request);
  assert.equal(await p.locator("#noteShareBtn").isDisabled(), true);
  await p.keyboard.press("Escape");
  await p.locator(".note.you").click();
  assert.equal(await p.locator("#noteText").inputValue(), "🌷".repeat(59) + "😂");
  await p.evaluate((i) => window.treo.noteEdit({ request: i, shared: true }), request);
  assert.equal(await p.locator("#noteText").isVisible(), true);
  await p.evaluate(() => window.treo.noteEdit({ request: window.messages.at(-1).request, ready: true, open: true, audience: "Close friends" }));
  await p.locator("#noteText").press("Enter");
  assert.equal(await p.evaluate(() => window.messages.at(-1).op), "open");
  await p.locator("#noteText").press("Control+Enter");
  const command = await p.evaluate(() => window.messages.at(-1));
  assert.equal(command.op, "share");
  assert.equal(command.audience, "Close friends");
  assert.equal(await p.locator("#noteShareBtn").isDisabled(), true);
  await p.evaluate(() => window.treo.noteEdit({ request: window.messages.at(-1).request, shared: true }));
  assert.equal(await p.locator("#noteText").isVisible(), false);
});

test("AI suggestions do not share or overwrite drafts, and signing out clears the editor", async (t) => {
  const p = await fixture(t, true);
  assert.equal(await p.evaluate(() => window.treo.draftNote("First draft")), true);
  assert.equal(await p.locator("#noteText").inputValue(), "First draft");
  await p.locator("#noteText").fill("My edit");
  assert.equal(await p.evaluate(() => window.treo.draftNote("Second draft")), true);
  assert.equal(await p.locator("#noteText").inputValue(), "My edit");
  assert.equal(await p.locator("#noteSuggestion textarea").inputValue(), "Second draft");
  assert.equal(await p.evaluate(() => window.messages.some((m) => m.op === "share")), false);
  await p.evaluate(() => window.treo.render({ cfg: {}, loggedIn: false }));
  assert.equal(await p.locator("#noteText").isVisible(), false);
  assert.equal(await p.evaluate(() => window.treo.draftNote("Should not open")), false);
  await p.evaluate(() => window.treo.render({ cfg: {}, loggedIn: true }));
  await p.locator(".note.you").click();
  assert.equal(await p.locator("#noteText").inputValue(), "");
});
