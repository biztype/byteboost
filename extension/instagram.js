// Instagram: a download button beside every post's Save button, for photos as well as videos.
// Photos and slides are sent at full size; a post that is one video goes through yt-dlp.
(() => {
  if (window.__byteboostInstagram) return;
  window.__byteboostInstagram = true;
  // After an update the new version takes over from the one that was already in this page.
  document.dispatchEvent(new Event('byteboost-instagram-replaced'));

  const TAG = 'byteboost-post-button';
  // The number Instagram's own website sends with its requests.
  const APP_ID = '936619743392459';
  const LETTERS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_';
  const POST = /\/(?:p|reel|reels|tv)\/([\w-]+)/;

  let enabled = true;
  const posts = new Map(); // short code -> its files, so a second click asks nothing

  // ---- Which post, and what is in it.

  /** The short code of the post an action bar belongs to ("Dgi9ho9CCeQ"), or ''. */
  function codeOf(bar) {
    // In the feed each post links to itself from its date. An opened post is the page's address.
    const date = bar.closest('article')?.querySelector('a[href*="/p/"] time, a[href*="/reel/"] time');
    const own = POST.exec(date?.closest('a').getAttribute('href') || '');
    return (own || POST.exec(location.pathname) || [])[1] || '';
  }

  const fileOf = (url) => new URL(url, location.href).pathname.split('/').pop();
  const biggest = (list) => [...(list || [])].sort((a, b) => b.width * b.height - a.width * a.height)[0];

  /** Every photo and video of a post at full size, from the data Instagram's own page uses. */
  async function load(code) {
    if (posts.has(code)) return posts.get(code);
    // Private posts have a longer code; the post's number is in the first 11 letters.
    let id = 0n;
    for (const letter of code.slice(0, 11)) id = id * 64n + BigInt(LETTERS.indexOf(letter));
    const reply = await fetch(`/api/v1/media/${id}/info/`, {
      headers: { 'X-IG-App-ID': APP_ID },
      signal: AbortSignal.timeout(8000),
    });
    if (!reply.ok) throw new Error(`Instagram answered ${reply.status}`);
    const post = (await reply.json()).items[0];
    const slides = post.carousel_media || [post];
    const files = slides.map((slide, index) => {
      const photo = biggest(slide.image_versions2?.candidates);
      const video = biggest(slide.video_versions);
      const url = (video || photo).url;
      const kind = /\.(\w{2,4})$/.exec(fileOf(url))?.[1] || (video ? 'mp4' : 'jpg');
      const number = slides.length > 1 ? `-${index + 1}` : '';
      return { url, video: Boolean(video), picture: photo ? fileOf(photo.url) : '', name: `${post.user?.username || 'instagram'}-${code}${number}.${kind}` };
    });
    if (posts.size > 50) posts.clear();
    posts.set(code, files);
    return files;
  }

  /** The post's own pictures and videos on the page, largest first (comments can hold small ones). */
  function pictures(bar) {
    const height = (element) => element.getBoundingClientRect().height;
    return [...(bar.closest('article') || document).querySelectorAll('img, video')]
      .filter((element) => element.getBoundingClientRect().width >= 200)
      .sort((a, b) => height(b) - height(a));
  }

  /** Whether a picture is the slide on screen and not one waiting beside it. */
  function onScreen(element) {
    const rect = element.getBoundingClientRect();
    const x = rect.left + rect.width / 2;
    const y = (Math.max(rect.top, 0) + Math.min(rect.bottom, innerHeight)) / 2;
    return document.elementsFromPoint(x, y).includes(element);
  }

  /** The slide being looked at, counted from 0, or -1 when it can't be told. */
  function current(bar, files) {
    if (files.length === 1) return 0;
    const shown = pictures(bar).filter(onScreen);
    for (const element of shown) {
      const source = element.currentSrc || element.src || '';
      const index = files.findIndex((file) => file.picture && source.includes(file.picture));
      if (index >= 0) return index;
    }
    // A video slide has no such name; each slide is moved sideways by its place in the row.
    const slide = shown[0]?.closest('li');
    if (slide) {
      const place = Math.round(new DOMMatrix(getComputedStyle(slide).transform).m41 / slide.getBoundingClientRect().width);
      if (place >= 0 && place < files.length) return place;
    }
    const number = bar.closest('article') && !POST.test(location.pathname) ? 0 : Number(new URLSearchParams(location.search).get('img_index'));
    return number >= 1 && number <= files.length ? number - 1 : -1;
  }

  // ---- The button.

  const STYLE = `
    :host { all: initial; position: relative; display: flex; flex: none; margin-right: -8px; font: 600 12.5px/1.35 "Segoe UI", system-ui, sans-serif; }
    /* No room beside Save: sit right under it, so Save stays where Instagram put it. */
    :host([below]) { position: absolute; top: 100%; right: 0; margin: 0; z-index: 1; }
    :host([below]) .go { height: 28px; }
    button { all: unset; box-sizing: border-box; cursor: pointer; }
    .go { display: flex; align-items: center; justify-content: center; width: 40px; height: 40px; color: inherit; border-radius: 8px; }
    .go:hover { opacity: .6; }
    button:focus-visible { outline: 2px solid #2563eb; outline-offset: -2px; }
    svg { width: 24px; height: 24px; }
    .go[data-state="busy"] { opacity: .5; cursor: progress; }
    .go[data-state="sent"] { color: #22c55e; }
    .go[data-state="error"] { color: #ef5858; }
    .pop { position: absolute; right: 0; bottom: 100%; z-index: 20; width: max-content; max-width: 230px; overflow: hidden; border-radius: 9px;
           background: #161a23; color: #f0f2f8; box-shadow: 0 4px 16px rgba(0,0,0,.45), 0 0 0 1px rgba(255,255,255,.1); }
    .pop:empty { display: none; }
    .pop span { display: block; padding: 8px 12px; }
    .pop button { display: block; width: 100%; padding: 9px 14px; white-space: nowrap; }
    .pop button:hover, .pop button:focus-visible { background: #2563eb; }`;
  // ByteBoost's mark in the color of the site's own icons, drawn by tools/make_logo.py.
  const ICON = `<svg viewBox="22 22 212 212" aria-hidden="true"><path class="byteboost-mark" d="M48.00 52.00A12.00 12.00 0 0 1 60.00 40.00L90.10 40.00A5.00 5.00 0 0 1 95.00 45.98L77.96 131.22A4.00 4.00 0 0 0 81.88 136.00L112.00 136.00A4.00 4.00 0 0 1 115.90 140.88L99.35 214.44A2.00 2.00 0 0 1 97.40 216.00L86.48 216.00A12.00 12.00 0 0 1 78.21 212.70L51.74 187.55A12.00 12.00 0 0 1 48.00 178.85ZM139.74 43.14A5.00 5.00 0 0 1 144.39 40.00L161.10 40.00A12.00 12.00 0 0 1 169.37 43.30L195.84 68.45A12.00 12.00 0 0 1 199.58 77.15L199.58 102.85A12.00 12.00 0 0 1 195.84 111.55L184.63 122.20A8.00 8.00 0 0 0 184.63 133.80L204.26 152.45A12.00 12.00 0 0 1 208.00 161.15L208.00 178.85A12.00 12.00 0 0 1 204.26 187.55L177.79 212.70A12.00 12.00 0 0 1 169.52 216.00L115.50 216.00A2.00 2.00 0 0 1 113.63 213.29L146.95 125.42A4.00 4.00 0 0 0 143.21 120.00L114.91 120.00A4.00 4.00 0 0 1 111.19 114.51Z" fill="currentColor"/></svg>`;

  const closers = new Set(); // open menus, closed by a click anywhere else

  function makeButton(bar) {
    const host = document.createElement(TAG);
    const shadow = host.attachShadow({ mode: 'closed' });
    shadow.innerHTML = `<style>${STYLE}</style><button class="go" title="Download with ByteBoost" aria-label="Download with ByteBoost">${ICON}</button><div class="pop" role="status"></div>`;
    const go = shadow.querySelector('.go');
    const pop = shadow.querySelector('.pop');
    let timer = 0;

    const close = () => {
      clearTimeout(timer);
      pop.replaceChildren();
      closers.delete(close);
      if (go.dataset.state !== 'busy') go.dataset.state = '';
    };

    function say(state, text) {
      close();
      go.dataset.state = state;
      const line = document.createElement('span');
      line.textContent = text;
      pop.append(line);
      timer = setTimeout(close, state === 'error' ? 5000 : 2600);
    }

    function send(message, done) {
      close();
      go.dataset.state = 'busy';
      try {
        chrome.runtime.sendMessage(message, (reply) => {
          if (chrome.runtime.lastError || !reply) say('error', 'ByteBoost was updated. Reload this page.');
          else if (reply.ok) say('sent', done);
          else say('error', reply.error || 'Could not reach ByteBoost');
        });
      } catch {
        // The extension was updated while this page was open.
        say('error', 'ByteBoost was updated. Reload this page.');
      }
    }

    const sendFiles = (files, done) => send({ type: 'byteboost-files', files: files.map(({ url, name }) => ({ url, name })) }, done);
    const sendPost = (code) => send({ type: 'parcel-download', url: `${location.origin}/p/${code}/`, quality: '' }, 'Video sent to ByteBoost');

    function ask(files, index) {
      close();
      const option = (text, chosen, done) => {
        const button = document.createElement('button');
        button.textContent = text;
        button.addEventListener('click', () => sendFiles(chosen, done));
        pop.append(button);
      };
      if (index >= 0) {
        const kind = files[index].video ? 'video' : 'photo';
        option(`This ${kind} (${index + 1} of ${files.length})`, [files[index]], `${kind === 'video' ? 'Video' : 'Photo'} sent to ByteBoost`);
      }
      const kind = files.every((file) => file.video) ? 'videos' : files.some((file) => file.video) ? 'photos and videos' : 'photos';
      option(`All ${files.length} ${kind}`, files, `${files.length} files sent to ByteBoost`);
      closers.add(close);
    }

    go.addEventListener('click', async () => {
      if (go.dataset.state === 'busy') return;
      if (closers.has(close)) return close();
      const code = codeOf(bar);
      if (!code) return say('error', 'Open the post first, then download it.');
      close();
      go.dataset.state = 'busy';
      let files;
      try {
        files = await load(code);
      } catch {
        // Instagram changed or refused: use what the page itself shows.
        go.dataset.state = '';
        const shown = pictures(bar).find(onScreen);
        if (shown?.tagName === 'IMG' && /^https:/.test(shown.currentSrc)) {
          const kind = /\.(\w{2,4})$/.exec(fileOf(shown.currentSrc))?.[1] || 'jpg';
          return sendFiles([{ url: shown.currentSrc, name: `instagram-${code}.${kind}` }], 'Sent the smaller photo. The full size was not available.');
        }
        return sendPost(code);
      }
      go.dataset.state = '';
      if (files.length > 1) return ask(files, current(bar, files));
      if (files[0].video) return sendPost(code);
      return sendFiles(files, 'Photo sent to ByteBoost');
    });

    // Instagram must not take these clicks for a like or for opening the post.
    for (const type of ['pointerdown', 'mousedown', 'mouseup', 'click', 'dblclick', 'keydown']) {
      host.addEventListener(type, (event) => {
        event.stopPropagation();
        if (type === 'click') for (const other of closers) if (other !== close) other();
      });
    }
    return host;
  }

  // ---- Finding the action bars: Like, Comment, Share… and Save, which is always last.

  function fit(host) {
    host.removeAttribute('below');
    const save = host.nextElementSibling;
    const bar = host.closest('section');
    if (!save || !bar) return;
    bar.style.zoom = '';
    const edge = bar.getBoundingClientRect().right - parseFloat(getComputedStyle(bar).paddingRight);
    // The icon itself: its button has empty space around it that may stick out.
    const end = () => (save.querySelector('svg') || save).getBoundingClientRect().right;
    const left = bar.getBoundingClientRect().left;
    const room = () => (edge - left) / (end() - left);
    if (end() <= edge + 1) return;
    // A little too tight: draw the row slightly smaller, so the button stays beside Save.
    if (room() >= 0.88) {
      bar.style.zoom = room().toFixed(3);
      return;
    }
    if (getComputedStyle(host.parentElement).position === 'static') host.parentElement.style.position = 'relative';
    host.setAttribute('below', '');
    // Another extension's button can still push Save out.
    if (room() < 1) bar.style.zoom = Math.max(room(), 0.8).toFixed(3);
  }

  function scan() {
    for (const host of document.querySelectorAll(TAG)) fit(host); // counts and other buttons change the room
    for (const bar of document.querySelectorAll('section')) {
      if (bar.querySelector(`${TAG}, section`)) continue;
      const icons = [...bar.querySelectorAll('svg[height="24"]')].filter((icon) => icon.closest('[role="button"], button'));
      if (icons.length < 3 || !codeOf(bar)) continue;
      const save = icons.at(-1);
      let cell = save.closest('[role="button"], button');
      // Instagram nests one button in another; stay beside the outer one.
      for (let outer = cell; (outer = outer.parentElement?.closest('[role="button"], button')) && bar.contains(outer); ) cell = outer;
      const row = cell.parentElement;
      const host = makeButton(bar);
      host.style.color = getComputedStyle(save).color;
      row.insertBefore(host, cell);
      const style = getComputedStyle(row);
      if (!style.display.includes('flex') || style.flexDirection !== 'row') Object.assign(row.style, { display: 'flex', flexDirection: 'row', alignItems: 'center' });
      fit(host);
    }
  }

  let waiting = 0;
  const later = () => {
    if (enabled && !waiting) waiting = setTimeout(() => { waiting = 0; if (enabled) scan(); }, 300);
  };

  function turn(on) {
    enabled = on;
    if (on) later();
    else {
      for (const button of document.querySelectorAll(TAG)) {
        button.closest('section')?.style.removeProperty('zoom');
        button.remove();
      }
    }
  }

  document.addEventListener('click', (event) => {
    // A button's own clicks are handled there, so clicking it again closes its menu.
    if (event.target.localName !== TAG) for (const close of closers) close();
  }, true);
  new MutationObserver(later).observe(document.documentElement, { childList: true, subtree: true });
  addEventListener('resize', later);
  document.addEventListener('byteboost-instagram-replaced', () => turn(false), { once: true });
  // The popup's switch for the video button also covers this one.
  chrome.storage.local.get({ videoButton: true }, (settings) => turn(settings.videoButton));
  chrome.storage.onChanged.addListener((changes) => { if (changes.videoButton) turn(changes.videoButton.newValue); });
})();
