// Treogram media export. Loaded in the visible web view after enhance.js.
(() => {
  "use strict";
  if (window.top !== window || !window.__treoEnhanced || window.__treoSavePost) return;

  const canExport = window.__treoCanExport;
  const MAX_BYTES = 128 * 1024 * 1024;
  const MAX_ITEMS = 20;
  const POST = 'article,[role="article"]';
  const SLIDE = 'li,[role="listitem"],[aria-posinset]';
  const albums = new WeakMap();
  const isVideo = node => node.tagName === "VIDEO";
  const toast = text => window.__treoToast?.(text);

  // Accept only media visible to this browser profile. No cookies, arbitrary
  // URL input, private endpoints, interception or reassembly of video streams.
  function allowed(url) {
    try {
      const u = new URL(url);
      if (u.protocol === "blob:") return u.origin === location.origin;
      if (location.protocol === "file:" || /^(localhost|127\.0\.0\.1)$/.test(location.hostname)) {
        return u.origin === location.origin || /^data:(image|video)\//.test(url);
      }
      return u.protocol === "https:" && !u.port && !u.username && !u.password &&
        /(^|\.)(cdninstagram\.com|fbcdn\.net)$/i.test(u.hostname);
    } catch (_) { return false; }
  }

  function postId(root) {
    const url = root.querySelector('a[href*="/p/"],a[href*="/reel/"]')?.pathname || location.pathname;
    return url.match(/\/(?:p|reels?)\/([\w-]{1,64})(?:\/|$)/)?.[1] || "";
  }

  // A neighboring slide can be inside the viewport but clipped by its
  // carousel. Rank slides by their intersection with the post as well.
  function area(node, root) {
    const r = node.getBoundingClientRect(), post = root.getBoundingClientRect();
    const width = Math.min(innerWidth, r.right, post.right) - Math.max(0, r.left, post.left);
    const height = Math.min(innerHeight, r.bottom, post.bottom) - Math.max(0, r.top, post.top);
    return Math.max(0, width) * Math.max(0, height);
  }

  function readItem(node, root) {
    const video = isVideo(node);
    if (!canExport(node) || node.srcObject || node.mediaKeys || node.closest('header,nav,a[href*="/stories/"]') ||
        /profile (picture|photo)/i.test(node.alt || "")) return null;
    const src = node.currentSrc || node.src;
    if (!allowed(src)) return null;
    const rect = node.getBoundingClientRect();
    if (rect.width < 100 || rect.height < 75) return null;
    const slot = node.closest(SLIDE);
    const slide = slot && root.contains(slot) ? slot : null;
    if (!video && slide?.querySelector("video")) return null; // video cover
    // Some carousels reuse a few nodes, positioned by translateX rather than DOM index.
    const position = slide?.getAttribute("aria-posinset") ?? slide?.dataset.index ??
      slide?.style.transform.match(/translate(?:X|3d)?\((-?[\d.]+)px/)?.[1];
    const order = position == null ? null : Number(position);
    return { src, video, order, poster: video && allowed(node.poster) ? node.poster : "" };
  }

  // While a post is mounted, remember slide URLs for carousels that remove
  // previously viewed slides. Require a stable permalink for this association.
  // No history or media is persisted and nothing is fetched until export.
  function remember(root, id, item) {
    let album = albums.get(root);
    if (album?.id !== id) {
      album = { id, items: new Map() };
      albums.set(root, album);
    }
    const key = item.order == null ? item.src : item.order;
    if (album.items.has(key) || album.items.size < MAX_ITEMS) album.items.set(key, item);
  }

  function capture(e) {
    const node = e.target;
    if (!node.matches?.("video,img") || !node.closest(SLIDE) || !canExport(node)) return;
    const root = node.closest(POST);
    if (!root) return;
    const id = postId(root);
    if (!id) return;
    const item = readItem(node, root);
    if (item) remember(root, id, item);
  }
  document.addEventListener("load", capture, true);
  document.addEventListener("loadedmetadata", capture, true);

  function collect(root, selected) {
    const id = postId(root);
    const nodes = root.matches("img,video") ? [root] : root.querySelectorAll("img,video");
    const live = new Map();
    let chosen = null, largest = 0;
    for (const node of nodes) {
      const item = readItem(node, root);
      if (!item) continue;
      const visible = area(node, root);
      if (visible > largest && (!selected || node === selected)) {
        chosen = item.src;
        largest = visible;
      }
      live.set(item.src, item);
      if (id && node.closest(SLIDE)) remember(root, id, item);
    }
    const current = live.get(chosen);
    if (!current) return null;
    const cache = albums.get(root);
    let items = Array.from(live.values());
    if (cache && cache.id === id) {
      const unique = new Map();
      for (const item of [...cache.items.values(), ...items]) unique.set(item.src, item);
      items = Array.from(unique.values());
      if (items.every(item => item.order !== null)) items.sort((a,b) => a.order - b.order);
    }
    // Always include the actual element under the cursor if the DOM is unusually large.
    items = items.length > MAX_ITEMS ? [current] : items;
    return { id, items, current, base: "Instagram-" + (id || Date.now()) };
  }

  // Never trust a response filename or save an HTML error page as a picture.
  function extension(bytes, video) {
    const header = String.fromCharCode(...bytes.subarray(0, 32));
    const brand = header.slice(4, 8) === "ftyp" ? header.slice(8, 12) : "";
    if (video) {
      if (/^(iso.|mp4.|avc1|M4V |dash)/.test(brand)) return "mp4";
      if (header.startsWith("\x1aE\xdf\xa3")) return "webm";
    } else {
      if (header.startsWith("\xff\xd8\xff")) return "jpg";
      if (header.startsWith("\x89PNG\r\n\x1a\n")) return "png";
      if (/^GIF8[79]a/.test(header)) return "gif";
      if (header.startsWith("RIFF") && header.slice(8,12) === "WEBP") return "webp";
      if (/^avi[fs]$/.test(brand)) return "avif";
    }
    throw new Error("This file format isn’t supported.");
  }

  async function load(item, remaining, signal) {
    const failed = item.video
      ? "Instagram didn’t provide a downloadable video file. Streaming clips can’t be saved."
      : "Instagram didn’t provide an accessible image file. Try reopening the post.";
    const tooBig = new RangeError("Exports are limited to 128 MB. Download individual items instead.");
    const timeout = new AbortController();
    const cancel = () => timeout.abort();
    signal.addEventListener("abort", cancel, { once: true });
    const timer = setTimeout(cancel, 60000);
    try {
      const response = await fetch(item.src, {
        signal: timeout.signal, credentials: "omit", mode: "cors", redirect: "error",
      });
      if (response.status !== 200 || !response.body) throw new Error(failed);
      if (Number(response.headers.get("Content-Length")) > remaining) throw tooBig;
      const reader = response.body.getReader();
      let size = 0;
      const parts = [];
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        if ((size += value.length) > remaining) throw tooBig;
        parts.push(value);
      }
      const bytes = new Uint8Array(await new Blob(parts).arrayBuffer());
      return { bytes, ext: extension(bytes, item.video) };
    } catch (error) {
      if (timeout.signal.aborted) throw new Error("Download timed out. Try again.");
      if (error instanceof TypeError) throw new Error(failed);
      throw error;
    } finally {
      clearTimeout(timer);
      signal.removeEventListener("abort", cancel);
      cancel();
    }
  }

  // ZIP "store" format. JPEG/video data is already compressed. The size and
  // item limits keep offsets within 32 bits and names are generated ASCII.
  const crcTable = Uint32Array.from({ length: 256 }, (_, value) => {
    for (let i = 0; i < 8; i++) value = (value >>> 1) ^ ((value & 1) ? 0xedb88320 : 0);
    return value;
  });

  function zip(files) {
    const body = [], directory = [];
    let offset = 0, dirSize = 0;
    function record(size, values, name = "") {
      const bytes = new Uint8Array(size + name.length), view = new DataView(bytes.buffer);
      for (const [index, value, wide] of values) {
        if (wide) view.setUint32(index, value, true);
        else view.setUint16(index, value, true);
      }
      bytes.set(new TextEncoder().encode(name), size);
      return bytes;
    }
    for (const { bytes, name } of files) {
      let crc = -1;
      for (let i = 0; i < bytes.length; i++) crc = (crc >>> 8) ^ crcTable[(crc ^ bytes[i]) & 255];
      const common = [[4, 20], [12, 33], [14, ~crc, true], [18, bytes.length, true], [22, bytes.length, true], [26, name.length]];
      const local = record(30, [[0, 0x04034b50, true], ...common], name);
      const central = record(46, [[0, 0x02014b50, true], [4, 20], ...common.map(([i, ...rest]) => [i + 2, ...rest]), [42, offset, true]], name);
      body.push(local, bytes);
      directory.push(central);
      offset += local.length + bytes.length;
      dirSize += central.length;
    }
    const end = record(22, [[0, 0x06054b50, true], [8, files.length], [10, files.length], [12, dirSize, true], [16, offset, true]]);
    return new Blob([...body, ...directory, end], { type: "application/zip" });
  }

  async function collage(files, signal) {
    const canvas = document.createElement("canvas");
    const columns = Math.ceil(Math.sqrt(files.length)), rows = Math.ceil(files.length / columns);
    const side = Math.min(1080, Math.floor(3072 / columns)), gap = 8;
    canvas.width = side * columns; canvas.height = side * rows;
    const ctx = canvas.getContext("2d");
    ctx.fillStyle = "#fff"; ctx.fillRect(0, 0, canvas.width, canvas.height);
    ctx.imageSmoothingQuality = "high";
    let i = 0;
    for (let row = 0; row < rows; row++) {
      const count = Math.ceil((files.length - i) / (rows - row));
      const width = canvas.width / count;
      for (let col = 0; col < count; col++, i++) {
        if (signal.aborted) return;
        const image = await createImageBitmap(new Blob([files[i].bytes]));
        try {
          const scale = Math.max((width - gap) / image.width, (side - gap) / image.height);
          const sw = (width - gap) / scale, sh = (side - gap) / scale;
          ctx.drawImage(image, (image.width - sw) / 2, (image.height - sh) / 2, sw, sh,
                        col * width + gap / 2, row * side + gap / 2, width - gap, side - gap);
        } finally { image.close(); }
      }
    }
    return new Promise(resolve => canvas.toBlob(resolve, "image/jpeg", 0.94));
  }

  const styles = [
    "dialog{box-sizing:border-box;width:min(420px,calc(100vw - 32px));max-height:calc(100vh - 36px);padding:20px;overflow:auto;color:var(--text);background:var(--elev);border:var(--hcw) solid var(--sep);border-radius:calc(var(--radius) + 6px);box-shadow:0 20px 60px #0003;font:400 var(--fs)/1.5 var(--font);text-align:left;pointer-events:auto}",
    "dialog::backdrop{background:#0006}",
    "*{box-sizing:border-box} [hidden]{display:none!important}",
    "button,a{appearance:none;cursor:pointer;display:flex;align-items:center;color:inherit;font:inherit;border:0;border-radius:var(--radius);background:none;text-align:left;padding:6px 10px;gap:12px}",
    "button:hover,a:hover{background:var(--hi)} :focus-visible{outline:2px solid var(--accent);outline-offset:1px}",
    "header{display:flex;align-items:center;justify-content:space-between;font-weight:650;font-size:1.3em}",
    "header button{line-height:1;font-size:20px;padding:6px 9px}",
    "p{font-size:.95em;color:var(--sub);margin:5px 0 12px} small{display:block;font-size:.92em;color:var(--sub);font-weight:400}",
    ".rail{display:flex;align-items:center;gap:6px;overflow:auto;scrollbar-width:thin;margin:12px -2px;padding:3px}",
    ".rail button{overflow:hidden;flex:none;justify-content:center;background:var(--btn);position:relative;isolation:isolate;width:64px;height:68px;padding:0;color:var(--text)}",
    ".rail button[aria-pressed=true]{outline:2px solid var(--accent);outline-offset:1px}",
    ".rail img{position:absolute;inset:0;width:100%;height:100%;object-fit:cover;z-index:-1}",
    ".rail span{position:absolute;bottom:3px;right:3px;font-size:11px;padding:0 4px;font-weight:600;color:#fff;background:#000b;border-radius:4px}",
    ".option,.ready{width:100%;font-weight:600;padding:11px 10px;line-height:1.5;margin:5px 0;background:var(--btn)}",
    ".option:hover{background:var(--press)}",
    ".option svg{color:var(--sub);width:21px;height:21px;flex:none}.option:hover svg{color:var(--accent)}",
    ".ready{justify-content:center;overflow-wrap:anywhere;text-decoration:none;background:var(--text);color:var(--elev)}.ready:hover{background:var(--text);opacity:.87}",
    ".status{margin:12px 0;overflow-wrap:anywhere}.status:empty{display:none}.foot{border-top:1px solid var(--sep);padding-top:12px;margin:14px 0 0}",
  ].join("\n");

  const iconPaths = {
    one: "M12 3v12m-5-5 5 5 5-5M4 16v4h16v-4",
    album: "M4 7h16v14H4zM3 3h18v4H3zm7 9h4",
    collage: "M3 3h18v18H3zM12 3v18m0-9h9",
  };
  const mime = { jpg: "image/jpeg", png: "image/png", webp: "image/webp", gif: "image/gif", avif: "image/avif", mp4: "video/mp4", webm: "video/webm" };
  let active = null;

  function open(root, data) {
    active?.close();
    const host = document.createElement("treo-export");
    const shadow = host.attachShadow({ mode: "closed" });
    const style = document.createElement("style");
    style.textContent = window.__treoUiVars() + styles;
    const dialog = document.createElement("dialog");
    dialog.setAttribute("aria-labelledby", "title");
    dialog.innerHTML = '<header><span id="title">Download media</span><button aria-label="Close">×</button></header>' +
      '<section><div class="rail" aria-label="Loaded media"></div><p></p><div class="options"></div></section>' +
      '<div role="status" class="status"></div><div class="actions"></div>' +
      '<p class="foot">Only save media you have permission to keep.</p>';
    shadow.append(style, dialog);
    document.documentElement.append(host);
    const q = selector => dialog.querySelector(selector);
    const controller = new AbortController(), signal = controller.signal;
    const rail = q(".rail"), options = q(".options"), actions = q(".actions"), status = q(".status");
    const { items, base } = data;
    const photos = items.filter(item => !item.video);
    let current = data.current, objectUrl, busy = false;
    const path = location.pathname;
    const valid = () => !signal.aborted && location.pathname === path && canExport(root) && postId(root) === data.id;
    const observer = new MutationObserver(() => { if (!valid()) close(); });
    const close = () => {
      if (signal.aborted) return;
      observer.disconnect();
      controller.abort();
      if (objectUrl) URL.revokeObjectURL(objectUrl);
      dialog.close(); host.remove();
      active = null;
    };
    active = { close };
    observer.observe(document, { childList: true, subtree: true, attributeFilter: ["data-treo-filtered"] });
    dialog.addEventListener("cancel", e => { e.preventDefault(); close(); });
    dialog.addEventListener("click", e => {
      if (e.target !== dialog) return;
      const r = dialog.getBoundingClientRect();
      if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) close();
    });
    q("header button").onclick = close;

    function option(kind, label, detail, subset) {
      const button = document.createElement("button");
      button.className = "option"; button.dataset.kind = kind;
      button.innerHTML = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"><path d="' +
        iconPaths[kind] + '"/></svg><span></span>';
      const title = button.querySelector("span");
      title.textContent = label;
      const sub = document.createElement("small");
      sub.textContent = detail; title.append(sub);
      button.onclick = e => { if (e.isTrusted && !busy) prepare(kind, subset); };
      options.append(button);
    }

    function render() {
      if (objectUrl) URL.revokeObjectURL(objectUrl);
      objectUrl = null;
      busy = false;
      actions.replaceChildren(); options.replaceChildren();
      status.textContent = "";
      q("section").hidden = false;
      for (const [index, button] of Array.from(rail.children).entries()) {
        button.setAttribute("aria-pressed", String(items[index] === current));
      }
      option("one", current.video ? "Video" : "Photo", "Save the selected file", [current]);
      if (items.length > 1) option("album", "Album · ZIP", items.length + " loaded items in one archive", items);
      if (photos.length > 1) option("collage", "Photo collage · JPEG", photos.length + " photos, cropped to fit the grid", photos);
    }

    function download(blob, name, note = "") {
      status.textContent = name + " is ready (" + Math.max(0.01, blob.size / 1048576).toFixed(2) + " MB)." + note;
      const link = document.createElement("a");
      link.href = objectUrl = URL.createObjectURL(blob);
      link.download = name;
      link.className = "ready";
      link.textContent = "Download file";
      link.onclick = e => {
        if (!e.isTrusted || !valid()) { e.preventDefault(); close(); return; }
        // Let the browser's download manager take ownership before revoking.
        objectUrl = null;
        setTimeout(() => URL.revokeObjectURL(link.href), 60000);
        setTimeout(close, 100);
      };
      if (typeof window.showSaveFilePicker === "function") {
        const save = document.createElement("button");
        save.className = "ready"; save.textContent = "Save as…";
        save.onclick = async e => {
          if (!e.isTrusted || !valid()) return;
          try {
            const handle = await window.showSaveFilePicker({
              suggestedName: name,
              types: [{ description: "Media", accept: { [blob.type]: ["." + name.split(".").pop()] } }],
              excludeAcceptAllOption: true,
            });
            if (!valid()) return;
            const stream = await handle.createWritable();
            await blob.stream().pipeTo(stream, { signal });
            close(); toast("Saved " + handle.name);
          } catch (error) {
            if (error.name !== "AbortError") status.textContent = "Couldn’t save there. Try the downloads folder.";
          }
        };
        actions.append(save);
        link.className = ""; link.textContent = "Use downloads folder";
      }
      actions.append(link);
      const back = document.createElement("button");
      back.textContent = "Back";
      back.onclick = () => { render(); options.firstElementChild.focus(); };
      actions.append(back);
      actions.firstElementChild.focus();
    }

    async function prepare(kind, subset) {
      if (!valid()) { close(); return; }
      busy = true; q("section").hidden = true;
      q("header button").focus();
      const files = [], skipped = [];
      let remaining = MAX_BYTES;
      try {
        for (const [index, item] of subset.entries()) {
          status.textContent = "Preparing " + (index + 1) + " of " + subset.length + "…";
          const number = items.indexOf(item) + 1;
          let file;
          try {
            file = await load(item, remaining, signal);
          } catch (error) {
            // A mixed carousel may contain a streamed clip beside accessible
            // photos. Name every omission before the user decides to save.
            if (signal.aborted || kind !== "album" || error instanceof RangeError) throw error;
            skipped.push(number);
            continue;
          }
          if (!valid()) { close(); return; }
          remaining -= file.bytes.length;
          file.name = base + "-" + String(number).padStart(2, "0") + "." + file.ext;
          files.push(file);
        }
        if (kind === "one") {
          const file = files[0];
          download(new Blob([file.bytes], { type: mime[file.ext] }), file.name);
        } else if (kind === "album") {
          if (!files.length) throw new Error("No loaded items were available for download.");
          const note = skipped.length ? " Included " + files.length + " of " + subset.length + ". Unavailable items (" + skipped.join(", ") + ") were skipped." : "";
          download(zip(files), base + ".zip", note);
        } else {
          status.textContent = "Arranging photos…";
          const image = await collage(files, signal);
          if (!signal.aborted && image) download(image, base + "-collage.jpg");
          else throw new Error("Couldn’t render this collage.");
        }
      } catch (error) {
        if (signal.aborted) return;
        render();
        status.textContent = error.message || "Couldn’t prepare this download.";
        options.firstElementChild.focus();
      }
    }

    rail.hidden = items.length < 2;
    if (!rail.hidden) items.forEach((item, index) => {
      const button = document.createElement("button");
      button.setAttribute("aria-label", (item.video ? "Video " : "Photo ") + (index + 1));
      const url = item.video ? item.poster : item.src;
      if (url) {
        const image = document.createElement("img");
        image.alt = ""; image.crossOrigin = "anonymous"; image.referrerPolicy = "no-referrer"; image.src = url;
        button.append(image);
      }
      const badge = document.createElement("span");
      badge.textContent = (item.video ? "▶ " : "") + (index + 1); button.append(badge);
      button.onclick = () => { current = item; render(); };
      rail.append(button);
    });
    q("section p").textContent = "For albums, browse all slides first. Only loaded items are included.";
    q("section p").hidden = rail.hidden && !root.querySelector(SLIDE);
    render();
    dialog.showModal();
    rail.querySelector('[aria-pressed="true"]')?.scrollIntoView({ block: "nearest", inline: "nearest" });
    options.firstElementChild.focus();
  }

  window.__treoSavePost = node => {
    if (!canExport(node)) { toast("Downloads are unavailable here."); return; }
    const selected = node.matches("img,video") ? node : null;
    const root = selected?.closest(POST) || node;
    const data = collect(root, selected);
    if (!data) { toast("No downloadable photo or video is visible in this post."); return; }
    open(root, data);
  };
  window.addEventListener("pagehide", () => active?.close());
  window.addEventListener("popstate", () => active?.close());
})();
