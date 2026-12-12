// IDM-style "Download with Parcel" button over videos and audio players.
// Runs in every page; shows the button only when the player is playing a whole file Parcel can fetch.
(() => {
  if (window.__parcelVideoButton) return;
  window.__parcelVideoButton = true;

  let enabled = true;
  let known = []; // whole media files the background worker saw this tab load
  let target = null; // the <video>/<audio> the button belongs to
  let hideTimer = 0;
  let resetTimer = 0;
  const dismissed = new WeakSet();

  chrome.storage.local.get({ videoButton: true }, (settings) => {
    enabled = settings.videoButton;
  });
  chrome.storage.onChanged.addListener((changes) => {
    if (changes.videoButton) {
      enabled = changes.videoButton.newValue;
      if (!enabled) hide();
    }
  });
  chrome.runtime.sendMessage({ type: 'parcel-list' }, (reply) => {
    if (!chrome.runtime.lastError && reply) known = reply.items || [];
  });
  chrome.runtime.onMessage.addListener((message) => {
    if (message.type === 'parcel-media') {
      known = message.items || [];
      if (target) place();
    }
  });

  // ---- The button, isolated from the page's styles in a closed shadow root.
  const host = document.createElement('parcel-download-button');
  const shadow = host.attachShadow({ mode: 'closed' });
  shadow.innerHTML = `
    <style>
      :host { all: initial; position: fixed; z-index: 2147483647; display: none; font: 600 12.5px/1 "Segoe UI", system-ui, sans-serif; }
      .bar { display: flex; align-items: stretch; border-radius: 9px; overflow: hidden; background: #2563eb; color: #ffffff;
             box-shadow: 0 4px 16px rgba(0,0,0,.35), 0 0 0 1px rgba(0,0,0,.08); }
      button { all: unset; cursor: pointer; display: flex; align-items: center; gap: 7px; padding: 8px 11px; }
      button:hover { background: rgba(255,255,255,.18); }
      button:focus-visible { outline: 2px solid #fff; outline-offset: -3px; }
      .close { padding: 8px 8px; border-left: 1px solid rgba(255,255,255,.22); font-size: 14px; }
      svg { width: 15px; height: 15px; flex: none; }
      .bar[data-state="sent"] { background: #22c55e; }
      .bar[data-state="error"] { background: #ef5858; color: #fff; }
      .menu { margin-top: 6px; min-width: 260px; max-width: 420px; border-radius: 9px; overflow: hidden; background: #161a23; color: #f0f2f8;
              box-shadow: 0 8px 24px rgba(0,0,0,.4); display: none; }
      .menu.open { display: block; }
      .menu button { display: block; width: 100%; box-sizing: border-box; padding: 9px 12px; font-weight: 400; }
      .menu button:hover { background: #1c212c; }
      .menu b { display: block; font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
      .menu small { color: #8d94a5; }
    </style>
    <div class="bar" part="bar">
      <button class="go" title="Download with ByteBoost">
        <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
          <path d="M8 2v8M4.5 6.5 8 10l3.5-3.5M2.5 10.5v3h11v-3"/></svg>
        <span class="label">Download with ByteBoost</span>
      </button>
      <button class="close" title="Hide for this video" aria-label="Hide for this video">×</button>
    </div>
    <div class="menu" role="menu"></div>`;
  const bar = shadow.querySelector('.bar');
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
    const width = bar.offsetWidth || 190;
    host.style.top = `${Math.max(8, Math.min(rect.top + 10, innerHeight - 50))}px`;
    host.style.left = `${Math.max(8, Math.min(rect.right - width - 10, innerWidth - width - 8))}px`;
  }

  function hide() {
    host.style.display = 'none';
    menu.classList.remove('open');
    target = null;
  }

  function mediaAt(x, y) {
    // Players lay controls over the video, so look beneath the top element too.
    for (const element of document.elementsFromPoint(x, y)) {
      if ((element.tagName === 'VIDEO' || element.tagName === 'AUDIO') && !dismissed.has(element)) return element;
      if (element === host) return target;
    }
    return null;
  }

  let pending = false;
  document.addEventListener(
    'pointermove',
    (event) => {
      if (!enabled || pending) return;
      pending = true;
      requestAnimationFrame(() => {
        pending = false;
        const player = mediaAt(event.clientX, event.clientY);
        if (player) {
          clearTimeout(hideTimer);
          if (player !== target) menu.classList.remove('open');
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
    resetTimer = setTimeout(() => {
      bar.dataset.state = '';
      label.textContent = 'Download with ByteBoost';
    }, 2600);
  }

  function download(item) {
    menu.classList.remove('open');
    label.textContent = 'Sending…';
    chrome.runtime.sendMessage(
      item.type === 'site'
        ? { type: 'parcel-download', url: item.url, quality: item.quality }
        : { type: 'parcel-download', url: item.url, name: item.name, mediaType: item.type, title: document.title, referrer: location.href },
      (reply) => {
        if (chrome.runtime.lastError || !reply) return flash('error', 'ByteBoost extension restarted, try again');
        if (reply.ok) flash('sent', 'Sent to ByteBoost');
        else flash('error', reply.error || 'Could not reach ByteBoost');
      },
    );
  }

  shadow.querySelector('.go').addEventListener('click', (event) => {
    event.stopPropagation();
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
    menu.classList.toggle('open');
  });

  shadow.querySelector('.close').addEventListener('click', (event) => {
    event.stopPropagation();
    if (target) dismissed.add(target);
    hide();
  });

  // Lets the extension's tests check which files a player offers.
  if (window.__parcelTesting) window.__parcelChoices = choices;

  // Clicks on the button must not pause or play the video underneath.
  for (const type of ['pointerdown', 'mousedown', 'mouseup', 'click', 'dblclick']) {
    host.addEventListener(type, (event) => event.stopPropagation());
  }
})();
