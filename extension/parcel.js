// Shared by the background worker and the popup: settings and the link to the Parcel app.

export const PARCEL = 'http://127.0.0.1:52817';

export const DEFAULTS = {
  // Catch downloads the browser starts and hand them to Parcel.
  enabled: true,
  // Space-separated file types to catch, such as "zip exe mp4". Empty catches everything.
  types: '',
  // Leave files smaller than this (KB) to the browser. 0 catches every size.
  minSizeKb: 0,
  // Show "Download with Parcel" over videos and audio players.
  videoButton: true,
};

export async function loadSettings() {
  return { ...DEFAULTS, ...(await chrome.storage.local.get(DEFAULTS)) };
}

/** The browser's name as the app lists it, or '' when it is another one. */
function browserName() {
  // Brave calls itself Chrome in its user agent, but lists its own name here.
  const brands = (navigator.userAgentData?.brands || []).map((entry) => entry.brand);
  const names = { Brave: 'Brave', 'Microsoft Edge': 'Edge', Opera: 'Opera', Vivaldi: 'Vivaldi', 'Google Chrome': 'Chrome' };
  const found = Object.keys(names).find((brand) => brands.includes(brand));
  return found ? names[found] : '';
}

/** Whether the Parcel app is running and answering. */
export async function ping() {
  try {
    // Browsers leave the Origin header out of an extension's GET requests, and the app only
    // answers requests that show they come from an extension. OPTIONS always carries it.
    const reply = await fetch(`${PARCEL}/ping?browser=${browserName()}`, { method: 'OPTIONS', signal: AbortSignal.timeout(1500) });
    return reply.ok;
  } catch {
    return false;
  }
}

let starting = null;

/** Starts the ByteBoost app when it is closed (Windows; see native/src/wake.rs). True once it answers. */
function startApp() {
  starting ??= (async () => {
    try {
      await chrome.runtime.sendNativeMessage('tech.biztype.byteboost', { start: true });
    } catch {
      return false; // Not registered: another system, or an extension kept in another folder.
    }
    for (let tries = 0; tries < 60; tries += 1) {
      if (await ping()) return true;
      await new Promise((resolve) => setTimeout(resolve, 250));
    }
    return false;
  })().finally(() => { starting = null; });
  return starting;
}

async function cookiesFor(url) {
  try {
    const cookies = await chrome.cookies.getAll({ url });
    return cookies.map((cookie) => `${cookie.name}=${cookie.value}`).join('; ');
  } catch {
    return '';
  }
}

/** Hands links to Parcel with the cookies and referrer the browser would have used. */
/** Downloads on their way to the app; the extension must not reload meanwhile. */
export const work = { sending: 0 };

export async function sendToParcel(urls, details) {
  work.sending += 1;
  try {
    return await send(urls, details);
  } finally {
    work.sending -= 1;
  }
}

async function send(urls, { filename = '', names = {}, referrer = '', quality = '' } = {}) {
  const links = [...new Set(urls.filter((url) => /^(https?:\/\/|magnet:\?)/i.test(url)))];
  if (links.length === 0) throw new Error('There are no web links to download.');
  const body = {
    urls: links,
    filename,
    names,
    referrer,
    // MEGA links need no cookies: the key is in the link.
    cookies: /^https?:\/\/(www\.)?mega\.(nz|io|co\.nz)\//i.test(links[0]) ? '' : await cookiesFor(links[0]),
    userAgent: navigator.userAgent,
    quality,
  };
  const post = () => fetch(`${PARCEL}/download`, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(4000),
  });
  let reply;
  try {
    reply = await post().catch(async (error) => {
      if (!(await startApp())) throw error;
      return post();
    });
  } catch {
    throw new Error('ByteBoost is not running. Open ByteBoost and try again.');
  }
  const answer = await reply.json().catch(() => ({}));
  if (!reply.ok || !answer.ok) throw new Error(answer.error || `ByteBoost answered ${reply.status}.`);
  return links.length;
}

/** The file type of a download, from its file name or its address. */
export function extensionOf(name, url) {
  const pick = (text) => {
    const last = (text || '').split(/[\\/]/).pop().split(/[?#]/)[0];
    const dot = last.lastIndexOf('.');
    return dot > 0 ? last.slice(dot + 1).toLowerCase() : '';
  };
  if (name) return pick(name);
  try {
    return pick(decodeURIComponent(new URL(url).pathname));
  } catch {
    return '';
  }
}
