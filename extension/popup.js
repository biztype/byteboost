import { loadSettings, ping, sendToParcel } from './parcel.js';

const $ = (id) => document.getElementById(id);

async function showStatus() {
  const status = $('status');
  const online = await ping();
  status.dataset.state = online ? 'online' : 'offline';
  status.querySelector('span').textContent = online ? 'Connected' : 'ByteBoost not running';
}

/** Firefox (and some Chromium setups) grant site access only when asked. */
async function checkAccess() {
  const wanted = { origins: ['<all_urls>'] };
  const has = await chrome.permissions.contains(wanted).catch(() => true);
  $('access').hidden = has;
  $('grant').onclick = async () => {
    // Must run straight from the click for the browser to show its prompt.
    const granted = await chrome.permissions.request(wanted).catch(() => false);
    $('access').hidden = granted;
    if (granted) showStatus();
  };
}

async function init() {
  checkAccess();
  const settings = await loadSettings();
  $('enabled').checked = settings.enabled;
  $('videoButton').checked = settings.videoButton;
  $('videoButton').addEventListener('change', (event) => chrome.storage.local.set({ videoButton: event.target.checked }));
  $('types').value = settings.types;
  $('minSize').value = settings.minSizeKb;

  $('enabled').addEventListener('change', (event) => chrome.storage.local.set({ enabled: event.target.checked }));
  $('types').addEventListener('change', (event) => chrome.storage.local.set({ types: event.target.value.trim() }));
  $('minSize').addEventListener('change', (event) => {
    const value = Math.max(0, Math.floor(Number(event.target.value) || 0));
    event.target.value = value;
    chrome.storage.local.set({ minSizeKb: value });
  });

  $('send').addEventListener('submit', async (event) => {
    event.preventDefault();
    const message = $('message');
    message.className = '';
    message.textContent = 'Sending…';
    try {
      const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
      await sendToParcel([$('link').value.trim()], { referrer: tab?.url ?? '' });
      message.className = 'good';
      message.textContent = 'Sent to ByteBoost.';
      $('link').value = '';
    } catch (error) {
      message.className = 'bad';
      message.textContent = error.message;
    }
    showStatus();
  });

  showStatus();
  showMedia();
  offerButtonBack();
}

/** After the × on a video: one click here brings its button back. */
async function offerButtonBack() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab) return;
  const reply = await chrome.tabs.sendMessage(tab.id, { type: 'byteboost-hidden' }).catch(() => null);
  $('showAgain').hidden = !reply?.hidden;
  $('showAgain').onclick = async () => {
    await chrome.tabs.sendMessage(tab.id, { type: 'byteboost-show' }).catch(() => {});
    $('showAgain').hidden = true;
  };
}

function sizeText(bytes) {
  if (!bytes) return 'size unknown';
  const units = ['B', 'KB', 'MB', 'GB'];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return `${value.toFixed(unit > 1 ? 1 : 0)} ${units[unit]}`;
}

/** Whole video and audio files the current tab has loaded, each with its own Download button. */
async function showMedia() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  if (!tab) return;
  const { items = [] } = (await chrome.runtime.sendMessage({ type: 'parcel-list', tabId: tab.id })) || {};
  $('media').hidden = items.length === 0;
  $('mediaList').replaceChildren(
    ...items.map((item) => {
      const row = document.createElement('li');
      const text = document.createElement('div');
      const name = document.createElement('b');
      name.textContent = item.type === 'stream' ? `Video stream (${item.name || new URL(item.url).hostname})` : item.name || new URL(item.url).hostname;
      name.title = item.url;
      const detail = document.createElement('small');
      detail.textContent =
        item.type === 'stream'
          ? `${item.stream || 'HLS'} stream · joined into one file by ByteBoost`
          : `${(item.type.split('/')[1] || 'media').toUpperCase()} · ${sizeText(item.size)}`;
      text.append(name, detail);
      const go = document.createElement('button');
      go.type = 'button';
      go.textContent = 'Download';
      go.addEventListener('click', async () => {
        const reply = await chrome.runtime.sendMessage({
          type: 'parcel-download', url: item.url, name: item.name, mediaType: item.type, title: tab.title, referrer: tab.url,
        });
        go.textContent = reply?.ok ? 'Sent' : 'Failed';
        if (!reply?.ok) $('message').className = 'bad';
        if (!reply?.ok) $('message').textContent = reply?.error || 'Could not reach ByteBoost.';
      });
      row.append(text, go);
      return row;
    }),
  );
}

init();
