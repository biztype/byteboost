// Spots video and audio a tab loads, so the page can offer to download it, like 1DM and IDM:
// whole files (MP4, WebM, MP3…) and streaming playlists (HLS .m3u8, DASH .mpd), which Parcel
// downloads with yt-dlp and joins with ffmpeg. The small pieces a stream is made of (.ts, .m4s)
// and YouTube's ranged requests are skipped: they are fragments, not the video.

const MEDIA_TYPE = /^(video|audio)\//i;
const STREAM_TYPE = /mp2t|mpegurl|dash\+xml|f4f|f4m/i;
const SEGMENT = /\.(ts|m4s|m3u8|mpd|f4m)(?:[?#]|$)/i;
const MANIFEST = /\.(m3u8|mpd)(?:[?#]|$)/i;
const MANIFEST_TYPE = /mpegurl|dash\+xml/i;
// Sites Parcel already handles from the page link (their own streams are not useful alone).
const PAGE_SITES = /(^|\.)(googlevideo\.com|youtube\.com|ytimg\.com)$/i;
const MEDIA_FILE = /\.(mp4|m4v|webm|mkv|mov|avi|flv|wmv|ogv|mp3|m4a|aac|ogg|oga|opus|wav|flac)(?:[?#]|$)/i;
const RANGED = /[?&](range|bytestart|byteend|sq)=/i;
const MIN_SIZE = 512 * 1024;
const LIMIT = 30;

const EXTENSIONS = {
  'video/mp4': 'mp4', 'video/webm': 'webm', 'video/x-matroska': 'mkv', 'video/quicktime': 'mov',
  'video/x-flv': 'flv', 'video/ogg': 'ogv', 'audio/mpeg': 'mp3', 'audio/mp4': 'm4a', 'audio/aac': 'aac',
  'audio/ogg': 'ogg', 'audio/webm': 'webm', 'audio/wav': 'wav', 'audio/x-wav': 'wav', 'audio/flac': 'flac',
};

/** Total file size from Content-Range ("bytes 0-99/12345") or Content-Length. */
export function totalSize(headers) {
  const range = /\/(\d+)\s*$/.exec(headers['content-range'] || '');
  if (range) return Number(range[1]);
  const length = Number(headers['content-length']);
  return Number.isFinite(length) ? length : 0;
}

/** A media file worth offering, or null. `details` is a webRequest onHeadersReceived event. */
export function mediaFrom(details) {
  if (details.tabId < 0 || !/^https?:\/\//i.test(details.url)) return null;
  if (details.statusCode && details.statusCode >= 400) return null;
  const headers = Object.fromEntries((details.responseHeaders || []).map((h) => [h.name.toLowerCase(), h.value || '']));
  const type = (headers['content-type'] || '').split(';')[0].trim().toLowerCase();
  const url = details.url;
  const { pathname, hostname } = new URL(url);
  const looksLikeFile = MEDIA_FILE.test(pathname);
  if ((MANIFEST.test(pathname) || MANIFEST_TYPE.test(type)) && !PAGE_SITES.test(hostname)) {
    const kind = /\.mpd$/i.test(pathname) || /dash/i.test(type) ? 'DASH' : 'HLS';
    return { url, type: 'stream', stream: kind, size: 0, name: nameFrom(url, headers) };
  }
  if (STREAM_TYPE.test(type) || SEGMENT.test(url) || RANGED.test(url)) return null;
  if (!MEDIA_TYPE.test(type) && !(looksLikeFile && type === 'application/octet-stream')) return null;
  // Scripts fetching media are usually streaming players; trust them only for real file links.
  if (details.type !== 'media' && !looksLikeFile) return null;
  const size = totalSize(headers);
  if (size > 0 && size < MIN_SIZE) return null;
  return { url, type: MEDIA_TYPE.test(type) ? type : '', size, name: nameFrom(url, headers) };
}

function nameFrom(url, headers) {
  const disposition = /filename\*?=(?:UTF-8'')?"?([^";]+)"?/i.exec(headers['content-disposition'] || '');
  if (disposition) {
    try {
      return decodeURIComponent(disposition[1]).trim();
    } catch {
      return disposition[1].trim();
    }
  }
  try {
    return decodeURIComponent(new URL(url).pathname.split('/').pop() || '');
  } catch {
    return '';
  }
}

/** A file name for saving: the media's own name, or the page title plus the right extension. */
export function saveName(item, title) {
  // A stream's own name is its playlist ("master.m3u8"); the page title says what it is.
  if (item.type !== 'stream' && /\.[a-z0-9]{2,5}$/i.test(item.name)) return item.name;
  // Small files are not looked at beforehand, so only the link tells their type.
  const linked = item.type === 'stream' ? '' : MEDIA_FILE.exec((item.url || '').split(/[?#]/)[0])?.[1].toLowerCase();
  const extension = EXTENSIONS[item.type] || linked || (item.type.startsWith('audio/') ? 'mp3' : 'mp4');
  const base = (title || item.name || 'video').replace(/[\\/:*?"<>|]+/g, ' ').replace(/\s+/g, ' ').trim().slice(0, 120);
  return `${base || 'video'}.${extension}`;
}

/** Media found per tab, kept in session storage so it survives the worker going to sleep. */
export async function mediaFor(tabId) {
  const key = `media:${tabId}`;
  return (await chrome.storage.session.get(key))[key] || [];
}

// Updates run one at a time so two files found together are both kept.
let queue = Promise.resolve();

export function remember(tabId, item) {
  const next = queue.then(() => add(tabId, item));
  queue = next.catch(() => {});
  return next;
}

async function add(tabId, item) {
  const list = await mediaFor(tabId);
  const index = list.findIndex((known) => known.url === item.url);
  if (index >= 0) {
    list[index] = { ...list[index], ...item, size: item.size || list[index].size };
  } else {
    list.unshift(item);
    list.length = Math.min(list.length, LIMIT);
  }
  await chrome.storage.session.set({ [`media:${tabId}`]: list });
  return list;
}

export async function forget(tabId) {
  await chrome.storage.session.remove(`media:${tabId}`);
}
