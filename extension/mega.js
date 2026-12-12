// "Download with ByteBoost" button on MEGA file and folder pages (mega.nz).
// MEGA downloads in the page itself, so there is no browser download for ByteBoost to catch;
// this sends the page's link instead. The key after # is part of the link and stays on this PC.
(() => {
  if (window.__byteboostMega || window.top !== window) return;
  window.__byteboostMega = true;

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
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 4v11m0 0-4.5-4.5M12 15l4.5-4.5M5 20h14"/></svg>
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
      if (chrome.runtime.lastError || !reply) return show('error', 'ByteBoost extension needs a reload');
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
  setInterval(update, 1000);
  update();
})();
