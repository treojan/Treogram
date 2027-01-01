// Run with Node 22+, playwright-core, FFmpeg and Chrome. Set CHROME_PATH to override.
// Every HTTP request is intercepted. This uses no accounts or external media.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const path = require("node:path");
const { crc32 } = require("node:zlib");
const { execFileSync } = require("node:child_process");
const { chromium } = require("playwright-core");

function checkZip(bytes) {
  const end = bytes.length - 22;
  assert.equal(bytes.readUInt32LE(end), 0x06054b50);
  assert.equal(bytes.readUInt16LE(end + 10), 3);
  let offset = bytes.readUInt32LE(end + 16);
  for (let index = 1; index <= 3; index++) {
    assert.equal(bytes.readUInt32LE(offset), 0x02014b50);
    const local = bytes.readUInt32LE(offset + 42);
    assert.equal(bytes.readUInt32LE(local), 0x04034b50);
    const length = bytes.readUInt16LE(offset + 28);
    const name = bytes.toString("ascii", offset + 46, offset + 46 + length);
    assert.equal(name, "Instagram-fixture-0" + index + ".png");
    const start = local + 30 + length;
    const data = bytes.subarray(start, start + bytes.readUInt32LE(offset + 20));
    assert.equal(data.toString("ascii", 1, 4), "PNG");
    assert.equal(crc32(data), bytes.readUInt32LE(offset + 16));
    offset += 46 + length;
  }
  assert.equal(offset, end);
}

async function run(browser) {
  const page = await browser.newPage({ viewport: { width: 900, height: 780 }, acceptDownloads: true });
  page.setDefaultTimeout(4000);
  const errors = [];
  page.on("pageerror", err => errors.push(err.message));
  await page.route("**/*", route => route.request().resourceType() === "document"
    ? route.fulfill({ contentType: "text/html", body:
      '<style>body{margin:40px} article{width:400px;position:relative} ul{display:flex;overflow:hidden;padding:0} li{list-style:none} video{display:block;background:#222;width:445px;height:245px} #overlay{position:absolute;top:0;width:400px;height:250px}</style>' +
      '<article><a href="/p/fixture/"></a><ul></ul><div id="overlay"></div></article><article><video muted></video></article>' })
    : route.abort());
  await page.addInitScript(() => {
    window.__TREO_ROLE = "main";
    window.__TREO_DEBUG = true;
    window.showSaveFilePicker = undefined;
    const attach = Element.prototype.attachShadow;
    Element.prototype.attachShadow = function (opts) {
      return attach.call(this, { ...opts, mode: "open" });
    };
  });
  await page.goto("https://www.instagram.com/p/fixture/");
  for (const script of ["enhance.js", "media.js"]) {
    await page.addScriptTag({ path: path.resolve(__dirname, "..", script) });
  }
  const webm = execFileSync("ffmpeg", ["-loglevel", "error", "-f", "lavfi", "-i",
    "color=c=0x114970:s=160x90:r=6:d=2", "-c:v", "libvpx", "-f", "webm", "pipe:1"], { windowsHide: true });
  await page.evaluate(async data => {
    const canvas = document.createElement("canvas");
    canvas.width = 400; canvas.height = 250;
    const ctx = canvas.getContext("2d");
    for (const color of ["#247b70", "#6370bb", "#ac4565"]) {
      ctx.fillStyle = color;
      ctx.fillRect(0, 0, 400, 250);
      const image = new Image();
      image.src = URL.createObjectURL(await new Promise(resolve => canvas.toBlob(resolve)));
      const li = document.createElement("li");
      li.setAttribute("aria-posinset", String(document.querySelector("ul").childElementCount + 1));
      li.append(image);
      document.querySelector("ul").append(li);
      await image.decode();
    }
    const video = document.querySelector("video");
    video.src = URL.createObjectURL(new Blob([Uint8Array.from(data)], { type: "video/webm" }));
    await new Promise((resolve, reject) => {
      video.onloadedmetadata = resolve;
      video.onerror = () => reject(new Error(video.error?.message || "Video load failed"));
      setTimeout(() => reject(new Error("Timed out loading test video")), 4000);
    });
  }, Array.from(webm));

  const bar = page.locator(".vbar.on"), modal = page.locator("treo-export dialog");
  const video = page.locator("video");
  const openAlbum = () => page.evaluate(() => window.__treoSavePost(document.querySelector("article")));
  const exportFile = async kind => {
    await page.locator("[data-kind=" + kind + "]").click();
    const waiting = page.waitForEvent("download", { timeout: 5000 });
    await page.locator("a[download]").click({ timeout: 3000 });
    const download = await waiting;
    const file = await fs.readFile(await download.path());
    await download.delete();
    await modal.waitFor({ state: "hidden" });
    return { file, name: download.suggestedFilename() };
  };

  // Right-click through the image's interaction layer.
  await page.locator("#overlay").click({ button: "right" });
  await page.getByText("Download photo…", { exact: true }).click();
  await modal.waitFor();
  if (process.env.MEDIA_SHOTS) await page.screenshot({ path: path.join(process.env.MEDIA_SHOTS, "treo-media.png") });
  assert.equal(await page.locator(".rail button").count(), 3);
  await page.getByLabel("Photo 2", { exact: true }).click();
  const photo = await exportFile("one");
  assert.equal(photo.name, "Instagram-fixture-02.png");
  assert.equal(photo.file.toString("ascii", 1, 4), "PNG");

  // A signed CDN URL is fetched normally. The Save As path uses only
  // the handle returned by the browser's user-controlled file picker.
  await page.route("https://scontent.cdninstagram.com/fixture.png", route => route.fulfill({
    headers: { "Access-Control-Allow-Origin": "*" }, contentType: "image/png", body: photo.file,
  }));
  await page.evaluate(async () => {
    const img = new Image(240, 180);
    img.src = "https://scontent.cdninstagram.com/fixture.png";
    document.body.prepend(img);
    await img.decode();
    window.saved = 0;
    window.showSaveFilePicker = async options => ({
      name: options.suggestedName,
      createWritable: async () => new WritableStream({ write(bytes) { window.saved += bytes.length; } }),
    });
    window.__treoSavePost(img);
  });
  await page.locator("[data-kind=one]").click();
  await page.getByText("Save as…", { exact: true }).click();
  await modal.waitFor({ state: "hidden" });
  assert.equal(await page.evaluate(() => window.saved), photo.file.length);
  await page.evaluate(() => { window.showSaveFilePicker = undefined; document.querySelector("body > img").remove(); });

  // Instagram can drop earlier slides as the carousel scrolls.
  await page.evaluate(() => document.querySelector("li").remove());
  await openAlbum();
  const archive = await exportFile("album");
  assert.equal(archive.name, "Instagram-fixture.zip");
  checkZip(archive.file);
  await openAlbum();
  const collage = await exportFile("collage");
  assert.equal(collage.name, "Instagram-fixture-collage.jpg");
  assert.deepEqual([...collage.file.subarray(0, 3)], [255, 216, 255]);
  await page.evaluate(() => {
    const broken = new Image(300, 180);
    broken.src = URL.createObjectURL(new Blob(["bad image"]));
    document.querySelector("article").append(broken);
  });
  await openAlbum();
  await page.locator("[data-kind=album]").click();
  await page.locator("treo-export [role=status]").filter({ hasText: "Included 3 of 4" }).waitFor();
  await page.keyboard.press("Escape");
  await page.evaluate(() => document.querySelector("article > img").remove());

  await video.hover();
  await bar.waitFor();
  const volume = page.locator("input.volume");
  const waitLevel = level => page.waitForFunction(expected => {
    const v = document.querySelector("video");
    return !v.muted && Math.abs(v.volume - expected) < .06;
  }, level);
  // Simulate a page canceling native range gestures and restoring its initial
  // muted state during the first volumechange. This must work on the first press.
  await page.evaluate(() => {
    const v = document.querySelector("video");
    window.addEventListener("pointerdown", e => e.preventDefault(), { capture: true, once: true });
    v.addEventListener("volumechange", () => {
      window.firstRequested = v.volume;
      v.muted = true;
      v.volume = 1;
    }, { once: true });
  });
  await volume.click();
  await page.waitForFunction(() => window.firstRequested !== undefined);
  await waitLevel(.5);
  assert.ok(Math.abs(await page.evaluate(() => window.firstRequested) - .5) < .06);
  const chosen = await video.evaluate(v => v.volume);
  // Keyboard volume, zero and mute/unmute must retain the last audible level.
  await volume.press("ArrowUp");
  assert.equal(await video.evaluate(v => v.volume), Math.round(chosen * 100 + 1) / 100);
  await volume.press("Home");
  assert.deepEqual(await video.evaluate(v => [v.volume, v.muted]), [0, true]);
  await page.locator("[data-v=mute]").click();
  await waitLevel(chosen);
  await page.locator("[data-v=mute]").click();
  assert.equal(await video.evaluate(v => v.muted), true);
  await page.keyboard.press("m");
  assert.equal(await video.evaluate(v => v.muted), false);
  await page.keyboard.press("m");
  assert.equal(await video.evaluate(v => v.muted), true);
  await page.locator("input.seek").click();
  assert.ok((await video.evaluate(v => v.currentTime)) > .5);
  await page.locator("input.volume").click();
  assert.equal(await video.evaluate(v => v.muted), false);
  assert.ok(Math.abs(await video.evaluate(v => v.volume) - .5) < .08);
  // A mounted clip inherits the cap but stays muted. An existing quieter
  // setting must not be increased by merely loading or playing another video.
  const caps = await page.evaluate(() => [1, .15, 0].map(level => {
    const next = document.createElement("video");
    next.muted = true; next.volume = level;
    document.body.append(next);
    next.dispatchEvent(new Event("loadedmetadata"));
    next.remove();
    return [next.volume, next.muted];
  }));
  assert.deepEqual(caps, [[await video.evaluate(v => v.volume), true], [.15, true], [0, true]]);
  // A reused video element must not inherit a delayed unmute from a drag
  // that started on an earlier Reel.
  const slider = await volume.boundingBox();
  await page.mouse.move(slider.x + slider.width * .3, slider.y + slider.height / 2);
  await page.mouse.down();
  await page.mouse.move(slider.x + slider.width * .7, slider.y + slider.height / 2);
  assert.ok(await video.evaluate(v => v.volume > .65));
  const original = await video.evaluate(v => {
    const old = v.src;
    v.src = URL.createObjectURL(new Blob(["another clip"]));
    v.muted = true;
    return old;
  });
  await page.mouse.move(slider.x + slider.width * .8, slider.y + slider.height / 2);
  await page.mouse.up();
  await page.waitForTimeout(110);
  assert.equal(await video.evaluate(v => v.muted), true);
  await video.evaluate((v, src) => new Promise(resolve => {
    URL.revokeObjectURL(v.src);
    v.onloadedmetadata = resolve;
    v.src = src;
  }), original);
  await video.hover();
  await page.locator("[data-v=speed]").click();
  assert.equal(await video.evaluate(v => v.playbackRate), 1.25);
  if (process.env.MEDIA_SHOTS) await page.screenshot({ path: path.join(process.env.MEDIA_SHOTS, "treo-player.png") });
  for (const width of [445, 354, 304, 224, 200]) {
    await video.evaluate((v, w) => { v.style.width = w + "px"; }, width);
    await video.hover();
    await page.waitForFunction(w => Math.abs(document.querySelector("treo-ui").shadowRoot.querySelector(".vbar").offsetWidth - w + 16) <= 1, width);
    assert.ok(await bar.evaluate(b => b.scrollWidth <= b.clientWidth), "player overflows at " + width);
  }
  await page.locator("[data-v=save]").click();
  const movie = await exportFile("one");
  assert.equal(movie.name, "Instagram-fixture-01.webm");
  assert.equal(movie.file.readUInt32BE(), 0x1a45dfa3);

  if (await page.evaluate(() => document.fullscreenEnabled)) {
    await video.evaluate(v => { v.style.width = "445px"; });
    await video.hover();
    await page.locator("[data-v=full]").click();
    await page.waitForFunction(() => document.fullscreenElement === document.querySelector("video"));
    await page.evaluate(() => document.exitFullscreen());
  }

  await page.evaluate(() => window.__treoApply({ videoControls: false, menuItems: ["copyLink"] }));
  await video.hover();
  await bar.waitFor({ state: "hidden" });
  await page.locator("#overlay").click({ button: "right" });
  assert.equal(await page.locator(".menu .mi").count(), 1);
  assert.equal(await page.getByText("Download photo…", { exact: true }).count(), 0);
  await page.keyboard.press("Escape");
  await page.evaluate(() => window.__treoApply({}));

  await page.evaluate(() => document.querySelector("article").setAttribute("data-treo-filtered", ""));
  await openAlbum(); assert.equal(await modal.count(), 0);
  await page.evaluate(() => document.querySelector("article").removeAttribute("data-treo-filtered"));
  await openAlbum(); await page.keyboard.press("Escape"); await modal.waitFor({ state: "hidden" });
  // Files are validated before offering a download.
  await page.evaluate(() => {
    const img = new Image(320, 180);
    img.src = URL.createObjectURL(new Blob(["<html>"], { type: "text/html" }));
    document.body.prepend(img);
    window.__treoSavePost(img);
  });
  await page.locator("[data-kind=one]").click();
  await page.locator("treo-export [role=status]").filter({ hasText: "format" }).waitFor();
  await page.keyboard.press("Escape");
  for (const path of ["/direct/t/12/", "/stories/example/5/", "/call/"]) {
    await page.evaluate(url => history.pushState(null, "", url), path);
    await openAlbum();
    assert.equal(await modal.count(), 0);
    await video.hover();
    await bar.waitFor({ state: "hidden" });
  }
  assert.deepEqual(errors, []);
  console.log("PASS media controls, photos, videos, ZIP entries + checksums, JPEG collage, exclusions and format validation");
}

(async () => {
  const browser = await chromium.launch(process.env.CHROME_PATH ? { executablePath: process.env.CHROME_PATH } : { channel: "chrome" });
  try { await run(browser); } finally { await browser.close(); }
})().catch(error => { console.error(error); process.exitCode = 1; });
