// "Download with ByteBoost" button on MEGA file and folder pages (mega.nz).
// MEGA downloads in the page itself, so there is no browser download for ByteBoost to catch;
// this sends the page's link instead. The key after # is part of the link and stays on this PC.
(() => {
  if (window.__byteboostMega || window.top !== window) return;
  window.__byteboostMega = true;
  // After an update the new version takes over from the one that was already in this page.
  document.dispatchEvent(new Event('byteboost-mega-replaced'));

  const LINK = /^\/(?:file|folder|embed)\/[\w-]{8}$|^\/$/;
  const hasKey = () => LINK.test(location.pathname) && /^#(?:!|F!)?[\w!/-]{20,}/.test(location.hash);

  const host = document.createElement('byteboost-mega-button');
  const shadow = host.attachShadow({ mode: 'closed' });
  shadow.innerHTML = `
    <style>
      :host { all: initial; position: fixed; right: 20px; bottom: 20px; z-index: 2147483647; display: none;
              font: 600 13px/1 "Segoe UI", system-ui, sans-serif; }
      button { all: unset; cursor: pointer; display: flex; align-items: center; gap: 8px; padding: 11px 16px;
               border-radius: 10px; background: #2563eb; color: #fff; box-shadow: 0 4px 16px rgba(0,0,0,.35); }
      button:hover { background: #1d4ed8; }
      button:focus-visible { outline: 2px solid #fff; outline-offset: 2px; }
      button[data-state="ok"] { background: #15803d; }
      button[data-state="error"] { background: #b91c1c; }
      svg { width: 16px; height: 16px; }
    </style>
    <button type="button" title="Send this MEGA link to ByteBoost">
      <svg viewBox="32 32 192 192" fill="currentColor" aria-hidden="true"><path class="byteboost-mark" d="M48.00 44.00A12.00 12.00 0 0 1 60.00 32.00L95.30 32.00A5.00 5.00 0 0 1 100.20 37.98L79.96 139.22A4.00 4.00 0 0 0 83.88 144.00L113.88 144.00A4.00 4.00 0 0 1 117.76 148.97L99.38 222.49A2.00 2.00 0 0 1 97.44 224.00L86.78 224.00A12.00 12.00 0 0 1 78.15 220.33L51.36 192.58A12.00 12.00 0 0 1 48.00 184.25ZM137.74 35.14A5.00 5.00 0 0 1 142.39 32.00L160.80 32.00A12.00 12.00 0 0 1 169.43 35.67L196.21 63.42A12.00 12.00 0 0 1 199.58 71.75L199.58 101.34A12.00 12.00 0 0 1 196.21 109.67L183.89 122.45A8.00 8.00 0 0 0 183.89 133.55L204.64 155.06A12.00 12.00 0 0 1 208.00 163.39L208.00 184.25A12.00 12.00 0 0 1 204.64 192.58L177.85 220.33A12.00 12.00 0 0 1 169.22 224.00L109.06 224.00A2.00 2.00 0 0 1 107.18 221.32L145.04 117.37A4.00 4.00 0 0 0 141.29 112.00L112.91 112.00A4.00 4.00 0 0 1 109.19 106.51Z"/></svg>
      <span>Download with ByteBoost</span>
    </button>`;
  const button = shadow.querySelector('button');
  const label = shadow.querySelector('span');
  let resetTimer = 0;

  function show(state, text) {
    button.dataset.state = state;
    label.textContent = text;
    clearTimeout(resetTimer);
    if (state !== 'busy') resetTimer = setTimeout(() => show('', 'Download with ByteBoost'), 4000);
  }

  button.addEventListener('click', () => {
    show('busy', 'Sending…');
    chrome.runtime.sendMessage({ type: 'byteboost-mega', url: location.href }, (reply) => {
      if (chrome.runtime.lastError || !reply) return show('error', 'ByteBoost was updated. Reload this page.');
      if (reply.ok) show('ok', 'Sent to ByteBoost');
      else show('error', reply.error || 'Could not reach ByteBoost');
    });
  });

  function update() {
    if (!host.isConnected && document.documentElement) document.documentElement.appendChild(host);
    host.style.display = hasKey() ? 'block' : 'none';
  }
  // MEGA changes pages without reloading, so watch the address.
  addEventListener('hashchange', update);
  addEventListener('popstate', update);
  const timer = setInterval(update, 1000);
  update();
  document.addEventListener('byteboost-mega-replaced', () => {
    clearInterval(timer);
    removeEventListener('hashchange', update);
    removeEventListener('popstate', update);
    host.remove();
  }, { once: true });
})();
