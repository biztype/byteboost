// Catches browser downloads and right-click requests and sends them to Parcel.
import { forget, mediaFor, mediaFrom, remember, saveName } from './media.js';
import { extensionOf, loadSettings, ping, sendToParcel } from './parcel.js';
import { checkForUpdate, refreshOpenPages } from './update.js';

const MENU = {
  link: 'parcel-link',
  media: 'parcel-media',
  page: 'parcel-page',
  show: 'byteboost-show',
};

chrome.runtime.onInstalled.addListener(({ reason }) => {
  if (reason === 'update') refreshOpenPages();
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({ id: MENU.link, title: 'Download with ByteBoost', contexts: ['link'] });
    chrome.contextMenus.create({ id: MENU.media, title: 'Download this with ByteBoost', contexts: ['video', 'audio', 'image'] });
    chrome.contextMenus.create({ id: MENU.page, title: 'Download all links with ByteBoost', contexts: ['page'] });
    chrome.contextMenus.create({ id: MENU.show, title: 'Show the video download button again', contexts: ['page', 'video', 'audio'] });
  });
  refreshBadge();
});

chrome.runtime.onStartup.addListener(refreshBadge);
// Say hello whenever this worker starts, so the app can show "Installed" for this browser.
ping();
checkForUpdate();
chrome.storage.onChanged.addListener(refreshBadge);

async function refreshBadge() {
  const { enabled } = await loadSettings();
  await chrome.action.setBadgeBackgroundColor({ color: '#5c6b75' });
  await chrome.action.setBadgeText({ text: enabled ? '' : 'off' });
}

function notify(message) {
  chrome.notifications.create({
    type: 'basic',
    iconUrl: 'icons/128.png',
    title: 'ByteBoost',
    message,
  });
}

function wanted(item, url, settings) {
  const types = settings.types.toLowerCase().split(/[\s,;]+/).filter(Boolean).map((type) => type.replace(/^\./, ''));
  if (types.length > 0 && !types.includes(extensionOf(item.filename, url))) return false;
  const size = item.totalBytes > 0 ? item.totalBytes : item.fileSize;
  return !(settings.minSizeKb > 0 && size > 0 && size < settings.minSizeKb * 1024);
}

// Like IDM: when the browser starts a download, hold it, hand it to Parcel, then drop the
// browser's copy. If Parcel cannot be started the browser simply carries on.
chrome.downloads.onCreated.addListener(async (item) => {
  const url = item.finalUrl || item.url;
  if (!/^https?:\/\//i.test(url) || item.byExtensionId || item.byExtensionName || item.state !== 'in_progress') return;
  const settings = await loadSettings();
  if (!settings.enabled || !wanted(item, url, settings)) return;
  await chrome.downloads.pause(item.id).catch(() => {});
  try {
    const filename = item.filename ? item.filename.split(/[\\/]/).pop() : '';
    await sendToParcel([url], { filename, referrer: item.referrer });
    await chrome.downloads.cancel(item.id).catch(() => {});
    await chrome.downloads.erase({ id: item.id }).catch(() => {});
  } catch {
    await chrome.downloads.resume(item.id).catch(() => {});
  }
});

async function linksOnPage(tabId) {
  const [result] = await chrome.scripting.executeScript({
    target: { tabId },
    func: () => [...document.links].map((link) => link.href),
  });
  return result?.result ?? [];
}

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  try {
    const referrer = info.pageUrl || tab?.url || '';
    if (info.menuItemId === MENU.show && tab?.id !== undefined) {
      // Also turns the button back on if it was switched off in the popup.
      await chrome.storage.local.set({ videoButton: true });
      await chrome.tabs.sendMessage(tab.id, { type: 'byteboost-show' }).catch(() => {});
    } else if (info.menuItemId === MENU.link) {
      await sendToParcel([info.linkUrl], { referrer });
    } else if (info.menuItemId === MENU.media) {
      await sendToParcel([info.srcUrl], { referrer });
    } else if (info.menuItemId === MENU.page && tab?.id !== undefined) {
      const count = await sendToParcel(await linksOnPage(tab.id), { referrer });
      notify(`Sent ${count} link${count === 1 ? '' : 's'} to ByteBoost. Pick the ones you want in its New download window.`);
    }
  } catch (error) {
    notify(error.message);
  }
});

// ---- Video and audio: IDM-style "Download with Parcel" button.

chrome.webRequest.onHeadersReceived.addListener(
  (details) => {
    const item = mediaFrom(details);
    if (!item) return;
    remember(details.tabId, item).then((items) => {
      chrome.tabs.sendMessage(details.tabId, { type: 'parcel-media', items }).catch(() => {});
    });
  },
  { urls: ['<all_urls>'], types: ['media', 'xmlhttprequest', 'object', 'other'] },
  ['responseHeaders'],
);

// A new page in the tab starts with a clean list.
chrome.tabs.onUpdated.addListener((tabId, change) => {
  if (change.status === 'loading' && change.url) forget(tabId);
  checkForUpdate();
});
chrome.tabs.onRemoved.addListener((tabId) => forget(tabId));

chrome.runtime.onMessage.addListener((message, sender, reply) => {
  const tabId = message.tabId ?? sender.tab?.id;
  if (message.type === 'parcel-list') {
    mediaFor(tabId).then((items) => reply({ items }));
    return true;
  }
  if (message.type === 'byteboost-mega' && /^https:\/\/(www\.)?mega\.(nz|io|co\.nz)\//i.test(message.url || '')) {
    // MEGA: ByteBoost finds and decrypts the file itself; cookies and referrer are not needed.
    sendToParcel([message.url], { referrer: '' })
      .then(() => reply({ ok: true }))
      .catch((error) => reply({ ok: false, error: error.message }));
    return true;
  }
  if (message.type === 'byteboost-files') {
    // Instagram photos and slides: [{ url, name }].
    const files = message.files || [];
    const names = Object.fromEntries(files.map((file) => [file.url, file.name]));
    sendToParcel(files.map((file) => file.url), { filename: files.length === 1 ? files[0].name : '', names, referrer: 'https://www.instagram.com/' })
      .then(() => reply({ ok: true }))
      .catch((error) => reply({ ok: false, error: error.message }));
    return true;
  }
  if (message.type === 'parcel-download' && message.quality !== undefined) {
    // YouTube: Parcel fetches the video with yt-dlp, which names the file after its title.
    sendToParcel([message.url], { referrer: '', quality: message.quality })
      .then(() => reply({ ok: true }))
      .catch((error) => reply({ ok: false, error: error.message }));
    return true;
  }
  if (message.type === 'parcel-download') {
    const filename = saveName({ name: message.name || '', type: message.mediaType || '', url: message.url }, message.title);
    const page = message.referrer || sender.tab?.url || '';
    // Only a web page's address makes sense as the Referer Parcel sends.
    const referrer = /^https?:\/\//i.test(page) ? page : '';
    sendToParcel([message.url], { filename, referrer })
      .then(() => reply({ ok: true }))
      .catch((error) => reply({ ok: false, error: error.message }));
    return true;
  }
  return false;
});
