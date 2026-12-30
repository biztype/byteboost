// Sample downloads for looking at the design in a browser: add <script src="preview.js"></script> at the
// end of a copy of index.html. Not part of the app.
{
  const MB = 1048576, GB = 1024 * MB, q = new URLSearchParams(location.search);
  let id = 0;
  const kindOf = n => (KINDS.find(k => k[1].test(n))?.[0] ?? 'Other');
  const job = (name, host, state, total, share, o = {}) => ({ id: ++id, name, host, url: `https://${host}/${name}`, kind: kindOf(name), state, total, received: Math.round((total || 0) * share), speed: 0, eta: null, note: '', parts: [], folder: 'C:\\Users\\You\\Downloads', file: state === 'Complete' ? `C:\\Users\\You\\Downloads\\${name}` : null, when: 'today, 10:42', queue: 1, limit: 0, priority: 0, scan: state === 'Complete' ? 'clean' : null, rate: 0, ...o });
  const split = (n, share) => Array.from({ length: n }, (_, i) => ({ a: i / n, b: (i + 1) / n, at: Math.min(.97, share * (.6 + ((i * 37) % 10) / 12)), on: true }));
  const D = [
    job('ubuntu-26.04-desktop-amd64.iso', 'releases.ubuntu.com', 'Downloading', 5.7 * GB, .38, { parts: split(8, .38), rate: 11.3 * MB }),
    job('Big Buck Bunny 4K.mp4', 'download.blender.org', 'Downloading', 934 * MB, .64, { parts: split(12, .64), rate: 6.2 * MB }),
    job('holiday-photos.zip', 'share.example.net', 'Paused', 209 * MB, .29),
    job('annual-report-2026.pdf', 'files.example.com', 'Complete', 8 * MB, 1),
    job('podcast-episode-42.mp3', 'podcasts.example.com', 'Complete', 55.3 * MB, 1, { when: 'today, 9:15' }),
    job('Setup-Blender-5.1.exe', 'download.blender.org', 'Queued', 326 * MB, 0),
    job('dataset-archive.7z', 'mirror.example.org', 'Failed', 1.4 * GB, .52, { note: 'The website stopped answering. Your part is kept.' }),
    job('user-guide-and-warranty-information-for-the-whole-product-family-2026.pdf', 'support.example.com', 'Complete', 3.1 * MB, 1, { when: 'yesterday, 18:20' }),
  ];
  const T = {
    version: '2.0.0', agents: [['ByteBoost', 'ByteBoost/2.0.0'], ['Chrome', 'Mozilla/5.0 Chrome']], bridge: true, steps: null, trouble: null, ytdlp: null, update: { text: 'Free and open source.', button: 'Look for updates', busy: false }, os: 'windows', downloads: q.has('empty') ? [] : D, speed: 0,
    queues: [{ id: 1, name: 'Main queue', running: true, schedule: { enabled: false, days: 127, start: '22:00', stop: false, end: '06:00' } }, { id: 2, name: 'Night', running: false, schedule: { enabled: true, days: 31, start: '23:00', stop: true, end: '06:30' } }],
    week: [['Fri', 1.2 * GB], ['Sat', 3.4 * GB], ['Sun', .4 * GB], ['Mon', 2.2 * GB], ['Tue', 5.1 * GB], ['Wed', 1.7 * GB], ['Today', 4.2 * GB]],
    events: [{ task: 4, name: 'annual-report-2026.pdf', ok: true, message: 'Finished', when: 'today, 10:42' }, { task: 7, name: 'dataset-archive.7z', ok: false, message: 'The website stopped answering', when: 'today, 10:31' }, { task: 5, name: 'podcast-episode-42.mp3', ok: true, message: 'Finished', when: 'today, 9:15' }],
    browsers: [{ name: 'Chrome', page: 'chrome://extensions', added: true }, { name: 'Edge', page: 'edge://extensions', added: false }], extension: 'C:\\Program Files\\ByteBoost\\extension',
    phone: { address: 'http://192.168.1.20:52818', code: '', paired: [{ name: 'Android phone', when: 'Dec 20, 14:10', key: 'a' }] },
    tools: { video: true, videoText: 'Ready. YouTube, Instagram, TikTok, Pinterest and many more.', torrent: false, torrentText: 'Needs aria2, a free helper program.' },
    settings: { folder: 'C:\\Users\\You\\Downloads', simultaneous: 2, connections: 8, limit_kib: 0, user_agent: 'ByteBoost/2.0.0', max_tries: 5, retry_wait_secs: 10, connect_timeout_secs: 20, read_timeout_secs: 30, proxy: '', clipboard: true, theme: q.get('theme') || 'dark', browser_dialog: true, close_to_tray: true, notify: true, notify_sound: true, remote_enabled: false, auto_update: true, scan_downloads: true, limit_schedule: { enabled: false, days: 31, start: '09:00', end: '17:00', limit_kib: 1024 } },
  };
  const by = ids => T.downloads.filter(j => ids.includes(j.id)), push = () => window.state(structuredClone(T));
  const begin = j => { j.state = 'Downloading'; j.note = ''; j.rate = (3 + Math.random() * 8) * MB; j.total ||= 180 * MB; if (!j.parts.length) j.parts = split(8, j.received / j.total); j.parts.forEach(p => p.on = p.at < 1); };
  const rest = j => { j.state = 'Paused'; j.speed = 0; j.eta = null; j.parts.forEach(p => p.on = false); };
  window.demo = (c, o) => {
    const act = {
      pause: () => by(o.ids).filter(j => j.state === 'Downloading').forEach(rest), resume: () => by(o.ids).filter(j => ['Paused', 'Queued', 'Failed'].includes(j.state)).forEach(begin),
      pauseAll: () => T.downloads.filter(j => j.state === 'Downloading').forEach(rest), resumeAll: () => T.downloads.filter(j => ['Paused', 'Queued'].includes(j.state)).forEach(begin),
      remove: () => T.downloads = T.downloads.filter(j => !o.ids.includes(j.id)), limit: () => by(o.ids).forEach(j => j.limit = o.kib), priority: () => by(o.ids).forEach(j => j.priority = o.v), queue: () => by(o.ids).forEach(j => j.queue = o.queue),
      again: () => by([o.id]).forEach(j => { j.received = 0; j.parts = []; j.scan = null; begin(j); }), set: () => Object.assign(T.settings, o.s), run: () => T.queues.find(x => x.id === o.queue).running = o.on, schedule: () => T.queues.find(x => x.id === o.queue).schedule = o.schedule,
      newQueue: () => T.queues.push({ id: T.queues.length + 1, name: o.name, running: false, schedule: { enabled: false, days: 127, start: '22:00', stop: false, end: '06:00' } }), code: () => T.phone.code = '482915', unpair: () => T.phone.paired = [],
      add: () => o.links.split('\n').map(v => v.trim()).filter(Boolean).forEach(u => { const s = look(u); if (!s?.[4]) return; const j = job(s[3] ? 'My video.mp4' : s[1], s[2], 'Queued', 180 * MB, 0, { url: u }); if (o.start) begin(j); T.downloads.unshift(j); window.added({ ok: j.id }); }),
      open: () => toast('Opens the file'), folder: () => toast('Opens the folder'), checksum: () => window.checked({ value: 'ab12', kind: 'SHA-256', same: true }), grab: () => window.grabbed({ found: [{ url: 'https://example.com/a.pdf', kind: 'Documents', page: o.url }] }), openBrowser: () => toast(`Opens ${o.name}`),
    }[c];
    act?.(); push();
  };
  setInterval(() => {
    const run = T.downloads.filter(j => j.state === 'Downloading'); if (!run.length) return; T.speed = 0;
    for (const j of run) {
      j.speed = j.rate * (.88 + Math.random() * .24); T.speed += j.speed; j.received = Math.min(j.total, j.received + j.speed * .5); j.eta = (j.total - j.received) / j.speed; const s = j.received / j.total;
      j.parts.forEach((p, i) => { p.at = Math.min(1, p.at + (j.speed * .5 / j.total) * (.8 + ((i * 7) % 5) / 10)); p.on = p.at < 1; });
      if (s >= 1) { j.state = 'Complete'; j.speed = 0; j.parts = []; j.scan = 'clean'; j.when = 'just now'; j.file = j.folder + '\\' + j.name; }
    }
    push();
  }, 500);
  push(); if (q.get('page')) go(q.get('page')); if (q.has('add')) add(q.get('add'));
}
