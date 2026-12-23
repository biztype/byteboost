// Loads a new version by itself. ByteBoost replaces the files in the extension's folder,
// but the browser goes on with the old ones until the extension is reloaded.
// (Copies from an add-on store are updated by the browser; their files never change like this.)

import { work } from './parcel.js';

const EVERY = 20000;
let checked = 0;

async function versionInFolder() {
  const file = await fetch(chrome.runtime.getURL('manifest.json'), { cache: 'no-store' });
  return (await file.json()).version;
}

/** Reloads the extension when its folder holds another version. Cheap enough to call often. */
export async function checkForUpdate() {
  if (Date.now() - checked < EVERY) return;
  checked = Date.now();
  try {
    const found = await versionInFolder();
    if (found === chrome.runtime.getManifest().version) return;
    // Setup may still be copying.
    await new Promise((resolve) => setTimeout(resolve, 4000));
    if (!work.sending && (await versionInFolder()) === found) chrome.runtime.reload();
  } catch {
    // The file is being replaced right now; the next check finds it.
  }
}

/** Gives open pages the new buttons; the old ones there can no longer reach the extension. */
export async function refreshOpenPages() {
  const tabs = await chrome.tabs.query({ url: ['http://*/*', 'https://*/*'], discarded: false });
  for (const tab of tabs) {
    for (const script of chrome.runtime.getManifest().content_scripts) {
      if (!script.matches.some((match) => fits(match, tab.url))) continue;
      chrome.scripting.executeScript({ target: { tabId: tab.id, allFrames: Boolean(script.all_frames) }, files: script.js }).catch(() => {});
    }
  }
}

// Whether an address fits a pattern: any site ("http://*/…") or one ("https://mega.nz/…").
function fits(match, address) {
  const [scheme, rest] = match.split('://');
  const host = rest.split('/')[0];
  const url = new URL(address);
  return url.protocol === `${scheme}:` && (host === '*' || url.host === host);
}
