// IDM-style "Download with Parcel" button over videos and audio players.
// Runs in every page; shows the button only when the player is playing a whole file Parcel can fetch.
(() => {
  if (window.__parcelVideoButton) return;
  window.__parcelVideoButton = true;
  // After an update the new version takes over from the one that was already in this page.
  document.dispatchEvent(new Event('byteboost-video-replaced'));

  let enabled = true;
  let known = []; // whole media files the background worker saw this tab load
  let target = null; // the <video>/<audio> the button belongs to
  let hideTimer = 0;
  let resetTimer = 0;
  let undoTimer = 0; // running while "Hidden. Undo" is showing
  // Players whose button was closed, with the video each one was showing then. Sites reuse one
  // player for many videos, so the button returns by itself with the next video.
  const dismissed = new WeakMap();

  chrome.storage.local.get({ videoButton: true }, (settings) => {
    enabled = settings.videoButton;
  });
  chrome.storage.onChanged.addListener((changes) => {
    if (changes.videoButton) {
      enabled = changes.videoButton.newValue;
      if (enabled) showAgain();
      else hide();
    }
  });
  chrome.runtime.sendMessage({ type: 'parcel-list' }, (reply) => {
    if (!chrome.runtime.lastError && reply) known = reply.items || [];
  });
  chrome.runtime.onMessage.addListener((message, sender, reply) => {
    if (message.type === 'parcel-media') {
      known = message.items || [];
      if (target) place();
    }
    if (message.type === 'byteboost-show') showAgain();
    // Every frame hears this; only one with a closed button answers.
    if (message.type === 'byteboost-hidden' && players().some(isDismissed)) reply({ hidden: true });
  });

  // ---- The button, isolated from the page's styles in a closed shadow root.
  const host = document.createElement('parcel-download-button');
  const shadow = host.attachShadow({ mode: 'closed' });
  shadow.innerHTML = `
    <style>
      :host { all: initial; position: fixed; z-index: 2147483647; display: none; font: 600 12.5px/1 "Segoe UI", system-ui, sans-serif; }
      /* A small icon that opens to the left when pointed at, so it covers little of the video.
         Drawn right to left: the icon stays under the pointer and the × is at the far end. */
      .wrap { display: flex; flex-direction: column; align-items: flex-end; }
      .bar { display: flex; flex-direction: row-reverse; align-items: stretch; border-radius: 8px; overflow: hidden; background: #2563eb; color: #ffffff;
             opacity: .85; box-shadow: 0 2px 8px rgba(0,0,0,.35), 0 0 0 1px rgba(0,0,0,.08); transition: opacity .15s; }
      .bar:hover, .bar:focus-within, .bar.open, .bar[data-state]:not([data-state=""]) { opacity: 1; }
      button { all: unset; cursor: pointer; display: flex; flex-direction: row-reverse; align-items: center; padding: 7px; }
      .label { max-width: 0; overflow: hidden; white-space: nowrap; transition: max-width .18s ease, margin .18s ease; }
      .close { display: none; }
      .bar:hover .label, .bar:focus-within .label, .bar.open .label, .bar[data-state]:not([data-state=""]) .label { max-width: 320px; margin: 0 7px 0 4px; }
      .bar:hover .close, .bar:focus-within .close, .bar.open .close { display: flex; }
      /* Touch screens can't point, so closing stays in reach. */
      @media (hover: none) { .close { display: flex; } }
      @media (prefers-reduced-motion: reduce) { .label, .bar { transition: none; } }
      button:hover { background: rgba(255,255,255,.18); }
      button:focus-visible { outline: 2px solid #fff; outline-offset: -3px; }
      .close { padding: 7px 8px; border-right: 1px solid rgba(255,255,255,.22); font-size: 14px; }
      svg { width: 15px; height: 15px; flex: none; }
      .bar[data-state="sent"] { background: #22c55e; }
      .bar[data-state="error"] { background: #ef5858; color: #fff; }
      .bar[data-state="hidden"] { background: #161a23; }
      .menu { margin-top: 6px; min-width: 260px; max-width: 420px; border-radius: 9px; overflow: hidden; background: #161a23; color: #f0f2f8;
              box-shadow: 0 8px 24px rgba(0,0,0,.4); display: none; }
      .menu.open { display: block; }
      .menu button { display: block; width: 100%; box-sizing: border-box; padding: 9px 12px; font-weight: 400; }
      .menu button:hover { background: #1c212c; }
      .menu b { display: block; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
      .menu small { color: #8d94a5; }
    </style>
    <div class="wrap">
    <div class="bar" part="bar">
      <button class="go" title="Download with ByteBoost" aria-label="Download with ByteBoost">
        <svg viewBox="32 32 192 192" fill="currentColor" aria-hidden="true"><path class="byteboost-mark" d="M48.00 44.00A12.00 12.00 0 0 1 60.00 32.00L95.30 32.00A5.00 5.00 0 0 1 100.20 37.98L79.96 139.22A4.00 4.00 0 0 0 83.88 144.00L113.88 144.00A4.00 4.00 0 0 1 117.76 148.97L99.38 222.49A2.00 2.00 0 0 1 97.44 224.00L86.78 224.00A12.00 12.00 0 0 1 78.15 220.33L51.36 192.58A12.00 12.00 0 0 1 48.00 184.25ZM137.74 35.14A5.00 5.00 0 0 1 142.39 32.00L160.80 32.00A12.00 12.00 0 0 1 169.43 35.67L196.21 63.42A12.00 12.00 0 0 1 199.58 71.75L199.58 101.34A12.00 12.00 0 0 1 196.21 109.67L183.89 122.45A8.00 8.00 0 0 0 183.89 133.55L204.64 155.06A12.00 12.00 0 0 1 208.00 163.39L208.00 184.25A12.00 12.00 0 0 1 204.64 192.58L177.85 220.33A12.00 12.00 0 0 1 169.22 224.00L109.06 224.00A2.00 2.00 0 0 1 107.18 221.32L145.04 117.37A4.00 4.00 0 0 0 141.29 112.00L112.91 112.00A4.00 4.00 0 0 1 109.19 106.51Z"/></svg>
        <span class="label">Download</span>
      </button>
      <button class="close" title="Hide for this video" aria-label="Hide for this video">×</button>
    </div>
    <div class="menu" role="menu"></div>
    </div>`;
  const bar = shadow.querySelector('.bar');
  const go = shadow.querySelector('.go');
  const label = shadow.querySelector('.label');
  const menu = shadow.querySelector('.menu');

  const size = (bytes) => {
    if (!bytes) return 'size unknown';
    const units = ['B', 'KB', 'MB', 'GB'];
    let value = bytes;
    let unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit += 1;
    }
    return `${value.toFixed(unit > 1 ? 1 : 0)} ${units[unit]}`;
  };

  /** "MP4", "WEBM"…: from the media type, else from the file's extension. */
  const kindOf = (item) => {
    const fromType = (item.type || '').split('/')[1];
    if (fromType) return fromType.toUpperCase();
    const match = /\.([a-z0-9]{2,5})$/i.exec(new URL(item.url).pathname);
    return match ? match[1].toUpperCase() : 'MEDIA';
  };

  const QUALITIES = [
    ['', 'Best quality'],
    ['1080', '1080p'],
    ['720', '720p'],
    ['480', '480p'],
    ['audio', 'Audio only'],
  ];
  const SIMPLE = [
    ['', 'Best quality'],
    ['audio', 'Audio only'],
  ];

  // Video sites Parcel downloads from the post's own link (through yt-dlp). `page` matches a
  // single-video address; `post` finds the post a video in a feed belongs to.
  const SITES = [
    { name: 'YouTube', host: /(^|\.)(youtube\.com|youtube-nocookie\.com)$/, qualities: QUALITIES,
      link: () => {
        const id = new URLSearchParams(location.search).get('v') ||
          (/^\/(?:shorts|live|embed)\/([\w-]{6,})/.exec(location.pathname) || [])[1];
        return id ? `https://www.youtube.com/watch?v=${id}` : null;
      } },
    { name: 'Instagram', host: /(^|\.)instagram\.com$/, qualities: SIMPLE,
      page: /^\/(?:[\w.]+\/)?(?:p|reel|reels|tv)\/[\w-]+|^\/stories\/[\w.]+\/\d+/, post: 'a[href*="/p/"], a[href*="/reel/"]' },
    { name: 'Pinterest', host: /(^|\.)pinterest\.[a-z.]+$/, qualities: SIMPLE, page: /^\/pin\/[\w-]+/, post: 'a[href*="/pin/"]' },
    { name: 'TikTok', host: /(^|\.)tiktok\.com$/, qualities: SIMPLE, page: /\/video\/\d+/, post: 'a[href*="/video/"]' },
    { name: 'Facebook', host: /(^|\.)facebook\.com$/, qualities: QUALITIES, page: /^\/(?:reel\/|watch)|\/videos\//, post: 'a[href*="/videos/"], a[href*="/reel/"]' },
    { name: 'X', host: /(^|\.)(x\.com|twitter\.com)$/, qualities: QUALITIES, page: /\/status\/\d+/, post: 'a[href*="/status/"]' },
    { name: 'Vimeo', host: /(^|\.)vimeo\.com$/, qualities: QUALITIES, page: /^\/(?:video\/)?\d+/ },
    { name: 'Dailymotion', host: /(^|\.)dailymotion\.com$/, qualities: QUALITIES, page: /^\/video\// },
    { name: 'Reddit', host: /(^|\.)reddit\.com$/, qualities: QUALITIES, page: /\/comments\//, post: 'a[href*="/comments/"]' },
    { name: 'Twitch', host: /(^|\.)twitch\.tv$/, qualities: QUALITIES, page: /\/videos\/\d+|\/clip\// },
  ];

  /** The nearest post link around a player in a feed: the first ancestor that holds one. */
  function nearestLink(player, selector) {
    let element = player;
    for (let depth = 0; depth < 15 && element; depth += 1) {
      element = element.parentElement;
      const link = element && element.querySelector(selector);
      if (link && link.href) return link.href;
    }
    return null;
  }

  /** The video-site post this player shows, as { url, site }, or null. */
  function pageLink(player) {
    const site = SITES.find((entry) => entry.host.test(location.hostname));
    if (!site) return null;
    let url = site.link ? site.link() : null;
    if (!url && site.page) {
      const match = site.page.exec(location.pathname);
      // On a single post the page itself is the link; keep it clean of tracking parameters.
      if (match) url = site.name === 'Instagram' ? `${location.origin}${match[0]}/` : location.href.split('#')[0];
    }
    if (!url && site.post && player) url = nearestLink(player, site.post);
    return url ? { url, site } : null;
  }

  /** Files this player could be playing: its own src (if a real file) plus what the tab loaded. */
  function choices(player) {
    const page = pageLink(player);
    if (page && page.site.name === 'YouTube') return siteChoices(page);
    const fromPage = page ? siteChoices(page) : [];
    return fromPage.concat(mediaChoices(player).filter((item) => !page || item.type === 'stream'));
  }

  function siteChoices(page) {
    return page.site.qualities.map(([quality, label]) => ({
      url: page.url, quality, name: label, type: 'site', site: page.site.name, size: 0,
    }));
  }

  function mediaChoices(player) {
    const own = [player.currentSrc, player.src, ...[...player.querySelectorAll('source')].map((source) => source.src)]
      .filter((url) => /^https?:\/\//i.test(url || ''));
    const list = [];
    for (const url of own) {
      const seen = known.find((item) => item.url === url);
      list.push(seen || { url, type: player.tagName === 'AUDIO' ? 'audio/' : '', size: 0, name: '' });
    }
    for (const item of known) {
      if (!list.some((entry) => entry.url === item.url)) list.push(item);
    }
    // Keep the kind that matches the player first (video for <video>).
    const kind = player.tagName === 'AUDIO' ? 'audio/' : 'video/';
    return [...new Map(list.map((item) => [item.url, item])).values()].sort(
      (a, b) => Number(b.type.startsWith(kind)) - Number(a.type.startsWith(kind)),
    );
  }

  function mount() {
    // In fullscreen only the fullscreen element is drawn; put the button inside it when we can.
    const full = document.fullscreenElement;
    const parent = full && full.tagName !== 'VIDEO' && full.tagName !== 'AUDIO' ? full : document.documentElement;
    if (host.parentNode !== parent) parent.appendChild(host);
  }

  function place() {
    if (!target || !target.isConnected) return hide();
    const rect = target.getBoundingClientRect();
    if (rect.width < 160 || rect.height < 40 || choices(target).length === 0) return hide();
    mount();
    host.style.display = 'block';
    host.style.top = `${Math.max(8, Math.min(rect.top + 10, innerHeight - 50))}px`;
    // Held by its right edge, so opening it never moves the icon from under the pointer.
    const page = document.documentElement.clientWidth || innerWidth;
    host.style.right = `${Math.max(8, Math.min(page - rect.right + 10, page - 48))}px`;
  }

  function hide() {
    host.style.display = 'none';
    openMenu(false);
    target = null;
    if (undoTimer) {
      clearTimeout(undoTimer);
      undoTimer = 0;
      rest();
    }
  }

  /** The button's everyday look. */
  function rest() {
    bar.dataset.state = '';
    label.textContent = 'Download';
    go.title = 'Download with ByteBoost';
  }

  function openMenu(open) {
    menu.classList.toggle('open', open);
    bar.classList.toggle('open', open);
    menu.style.transform = '';
    // The menu grows to the left; keep it on the page beside a narrow video.
    const left = open ? menu.getBoundingClientRect().left : 8;
    if (left < 8) menu.style.transform = `translateX(${8 - left}px)`;
  }

  const players = () => [...document.querySelectorAll('video, audio')];

  /** What a player is showing now: its post on a video site, else its file. */
  function showing(player) {
    const page = pageLink(player);
    return page ? page.url : player.currentSrc || player.src;
  }

  const isDismissed = (player) => dismissed.has(player) && dismissed.get(player) === showing(player);

  /** Brings back every button closed on this page. */
  function showAgain() {
    const closed = players().filter(isDismissed);
    for (const player of closed) dismissed.delete(player);
    if (undoTimer) hide();
    const visible = closed.find((player) => {
      const rect = player.getBoundingClientRect();
      return rect.bottom > 0 && rect.top < innerHeight;
    });
    if (enabled && visible) {
      target = visible;
      place();
    }
  }

  function mediaAt(x, y) {
    // Players lay controls over the video, so look beneath the top element too.
    for (const element of document.elementsFromPoint(x, y)) {
      if ((element.tagName === 'VIDEO' || element.tagName === 'AUDIO') && !isDismissed(element)) return element;
      if (element === host) return target;
    }
    return null;
  }

  let pending = false;
  document.addEventListener(
    'pointermove',
    (event) => {
      if (!enabled || pending || undoTimer) return;
      pending = true;
      requestAnimationFrame(() => {
        pending = false;
        const player = mediaAt(event.clientX, event.clientY);
        if (player) {
          clearTimeout(hideTimer);
          if (player !== target) openMenu(false);
          target = player;
          place();
        } else if (target && !menu.classList.contains('open')) {
          clearTimeout(hideTimer);
          hideTimer = setTimeout(hide, 1500);
        }
      });
    },
    { passive: true, capture: true },
  );
  addEventListener('scroll', () => target && place(), { passive: true, capture: true });
  addEventListener('resize', () => target && place(), { passive: true });
  document.addEventListener('fullscreenchange', () => target && place());

  function flash(state, text) {
    bar.dataset.state = state;
    label.textContent = text;
    clearTimeout(resetTimer);
    resetTimer = setTimeout(rest, 2600);
  }

  function download(item) {
    openMenu(false);
    clearTimeout(resetTimer);
    bar.dataset.state = 'busy';
    label.textContent = 'Sending…';
    chrome.runtime.sendMessage(
      item.type === 'site'
        ? { type: 'parcel-download', url: item.url, quality: item.quality }
        : { type: 'parcel-download', url: item.url, name: item.name, mediaType: item.type, title: document.title, referrer: location.href },
      (reply) => {
        if (chrome.runtime.lastError || !reply) return flash('error', 'ByteBoost was updated. Reload this page.');
        if (reply.ok) flash('sent', 'Sent to ByteBoost');
        else flash('error', reply.error || 'Could not reach ByteBoost');
      },
    );
  }

  go.addEventListener('click', (event) => {
    event.stopPropagation();
    if (undoTimer) return showAgain();
    if (!target) return;
    const list = choices(target);
    if (list.length === 1) return download(list[0]);
    menu.replaceChildren(
      ...list.map((item) => {
        const option = document.createElement('button');
        option.setAttribute('role', 'menuitem');
        const name = document.createElement('b');
        name.textContent =
          item.type === 'stream'
            ? `Video stream${item.name ? ` (${item.name})` : ''}`
            : item.name || new URL(item.url).pathname.split('/').pop() || item.url;
        const detail = document.createElement('small');
        detail.textContent =
          item.type === 'site'
            ? `${item.quality === 'audio' ? 'Audio' : 'Video'} · ${item.site} · downloaded with yt-dlp`
            : item.type === 'stream'
              ? `${item.stream || 'HLS'} stream · joined into one file · ${new URL(item.url).hostname}`
              : `${kindOf(item)} · ${size(item.size)} · ${new URL(item.url).hostname}`;
        option.append(name, detail);
        option.addEventListener('click', (click) => {
          click.stopPropagation();
          download(item);
        });
        return option;
      }),
    );
    openMenu(!menu.classList.contains('open'));
  });

  shadow.querySelector('.close').addEventListener('click', (event) => {
    event.stopPropagation();
    if (undoTimer || !target) return hide();
    dismissed.set(target, showing(target));
    openMenu(false);
    clearTimeout(resetTimer);
    // Say how to get it back before going away.
    bar.dataset.state = 'hidden';
    label.textContent = 'Hidden. Click to undo';
    go.title = 'Later: click the ByteBoost icon in the toolbar, then "Show the button again"';
    undoTimer = setTimeout(hide, 4000);
  });

  document.addEventListener('byteboost-video-replaced', () => {
    enabled = false;
    hide();
    host.remove();
  }, { once: true });

  // Lets the extension's tests check which files a player offers.
  if (window.__parcelTesting) Object.assign(window, { __parcelChoices: choices, __parcelShadow: shadow });

  // Clicks on the button must not pause or play the video underneath.
  for (const type of ['pointerdown', 'mousedown', 'mouseup', 'click', 'dblclick']) {
    host.addEventListener(type, (event) => event.stopPropagation());
  }
})();
