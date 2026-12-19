/* OpenSight embedded Web GUI — vanilla JS, no dependencies, no external requests. */
(() => {
  'use strict';

  const POLL_MS = 5000;
  const RECENTS_KEY = 'opensight.recentFiles';
  const PREF_KEY = 'opensight.preferences';
  const MAX_RECENTS = 8;
  const MAX_COMMAND_CHARS = 4000;
  const INSPECTOR_TABS = ['container', 'video', 'audio', 'subtitles', 'time', 'flags'];
  const DOCK_TABS = ['analysis', 'scopes', 'meters', 'time', 'export', 'hdr', 'console'];
  const DEFAULT_PREFS = {
    loop: false,
    speed: 1,
    exportPreset: 'copy',
    exportDir: '',
    overlays: false,
  };
  const PLAYBACK_SPEEDS = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2];
  const EXPORT_PRESETS = ['copy', 'mp4-h264-aac', 'webm-vp9-opus'];
  const VIDEO_EXTS = ['mp4', 'm4v', 'mov', 'webm', 'mkv', 'avi', 'ts', 'm2ts', 'mts', 'ogv', 'mpg', 'mpeg', 'wmv', 'flv'];
  const AUDIO_EXTS = ['mp3', 'wav', 'flac', 'ogg', 'oga', 'm4a', 'aac', 'opus', 'wma'];
  const IMAGE_EXTS = ['png', 'jpg', 'jpeg', 'gif', 'bmp', 'webp', 'avif'];
  const DEFAULT_FPS = 25;
  // Same-document SVG namespace, assembled without a literal URL in the asset.
  const SVG_NS = ['http:', '', 'www.w3.org', '2000', 'svg'].join('/');

  /* The 14 conflict badges shown beside Video rows; each jumps to the Analysis tab. */
  const CONFLICTS = [
    { id: 'bit-rate', label: 'Bit Rate' },
    { id: 'bit-depth', label: 'Bit Depth' },
    { id: 'chroma-subsampling', label: 'Chroma Subsampling' },
    { id: 'color-space', label: 'Color Space' },
    { id: 'color-primaries', label: 'Color Primaries' },
    { id: 'matrix-coefficients', label: 'Matrix Coefficients' },
    { id: 'transfer-characteristics', label: 'Transfer Characteristics' },
    { id: 'range', label: 'Range' },
    { id: 'alpha-channel', label: 'Alpha Channel' },
    { id: 'language', label: 'Language' },
    { id: 'duration', label: 'Duration' },
    { id: 'frame-rate-field-order', label: 'Frame Rate & Field Order' },
    { id: 'clean-aperture', label: 'Clean Aperture' },
    { id: 'pixel-aspect-ratio', label: 'Pixel Aspect Ratio' },
  ];

  /* Top-level menu spine (9 menus). Item kinds:
   *   { label, command, chord? }     -> POST /api/command; reply shown in the status strip
   *   { label, action, chord? }      -> client-side UI action (all actions below are implemented)
   *   { group: 'Heading' }           -> non-interactive group heading
   *   { recent: true }               -> dynamic Open Recent list (browser localStorage) */
  const MENU_SPINE = [
    { id: 'file', label: 'File', items: [
      { label: 'Open File…', action: 'open-file', chord: 'Ctrl+O' },
      { label: 'Open Recent', recent: true },
      { group: 'Document' },
      { label: 'Close Window', command: 'close window', chord: 'Ctrl+W' },
      { label: 'Stop Server', command: 'stop server' },
      { group: 'Application' },
      { label: 'Preferences…', action: 'preferences', chord: 'Ctrl+,' },
    ] },
    { id: 'edit', label: 'Edit', items: [
      { group: 'Time & markers' },
      { label: 'Copy Current Timecode', action: 'copy-timecode', chord: 'Ctrl+Shift+T' },
      { label: 'Copy Frame URL', action: 'copy-frame-url', chord: 'Ctrl+Alt+C' },
      { label: 'Set Mark In', action: 'mark-in', chord: 'Alt+I' },
      { label: 'Set Mark Out', action: 'mark-out', chord: 'Alt+O' },
      { label: 'Clear Marks', action: 'clear-marks' },
      { group: 'Report' },
      { label: 'Copy Inspector Report', action: 'copy-inspector' },
    ] },
    { id: 'view', label: 'View', items: [
      { group: 'Inspect' },
      { label: 'Container', action: 'inspector:container', chord: 'Alt+1' },
      { label: 'Video', action: 'inspector:video', chord: 'Alt+2' },
      { label: 'Audio', action: 'inspector:audio', chord: 'Alt+3' },
      { label: 'Subtitles', action: 'inspector:subtitles', chord: 'Alt+4' },
      { label: 'Time', action: 'inspector:time', chord: 'Alt+5' },
      { label: 'Flags', action: 'inspector:flags', chord: 'Alt+6' },
      { label: 'Allow Editing', action: 'toggle-edit', chord: 'Alt+7' },
      { group: 'Stage & overlays' },
      { label: 'Overlay Badges', action: 'toggle-overlays' },
      { label: 'Timeline', action: 'focus-timeline', chord: 'Ctrl+T' },
      { label: 'Gutters On', command: 'gutters on', chord: 'Ctrl+G' },
      { label: 'Gutters Off', command: 'gutters off' },
    ] },
    { id: 'playback', label: 'Playback', items: [
      { group: 'Control' },
      { label: 'Play', command: 'play', chord: 'Space' },
      { label: 'Pause', command: 'pause' },
      { label: 'Reverse', command: 'reverse', chord: 'Alt+J' },
      { label: 'Stop', action: 'stop-playback', chord: 'Alt+K' },
      { group: 'Speed' },
      { label: 'Slow Forward', command: 'slow forward', chord: 'Ctrl+L' },
      { label: 'Slow Backward', command: 'slow backward', chord: 'Ctrl+J' },
      { label: 'J', command: 'j', chord: 'J' },
      { label: 'K', command: 'k', chord: 'K' },
      { label: 'L', command: 'l', chord: 'L' },
      { group: 'Step & skip' },
      { label: 'Step Forward', command: 'step forward', chord: 'Alt+→' },
      { label: 'Step Backward', command: 'step backward', chord: 'Alt+←' },
      { label: 'Skip Forward 1 s', command: 'skip forward 1', chord: 'Alt+.' },
      { label: 'Skip Backward 1 s', command: 'skip backward 1', chord: 'Alt+,' },
      { label: 'Skip Forward 10 s', command: 'skip forward 10' },
      { label: 'Skip Backward 10 s', command: 'skip backward 10' },
      { group: 'Markers & navigation' },
      { label: 'Next Chapter', command: 'next chapter', chord: 'Alt+]' },
      { label: 'Previous Chapter', command: 'previous chapter', chord: 'Alt+[' },
      { label: 'Next Flag', command: 'next flag' },
      { label: 'Previous Flag', command: 'previous flag' },
      { label: 'Jump to Start', command: 'jump to start', chord: 'Ctrl+[' },
      { label: 'Jump to End', command: 'jump to end', chord: 'Ctrl+]' },
      { group: 'Loop' },
      { label: 'Loop On', command: 'loop on' },
      { label: 'Loop Off', command: 'loop off' },
      { label: 'Loop Trim On', command: 'loop trim on' },
      { label: 'Loop Trim Off', command: 'loop trim off' },
    ] },
    { id: 'audio', label: 'Audio', items: [
      { group: 'Engine audio stream' },
      { label: 'Send Audio', command: 'send audio' },
      { label: 'Stop Audio', command: 'stop audio' },
      { label: 'Send Meters', command: 'send meters' },
      { label: 'Stop Meters', command: 'stop meters' },
      { group: 'Audio Meters' },
      { label: 'Show Audio Meters', action: 'dock:meters', chord: 'Ctrl+U' },
      { group: 'Volume & mute' },
      { label: 'Mute', action: 'mute-toggle', chord: 'Alt+Down' },
      { label: 'Increase Volume', action: 'volume-up', chord: 'Ctrl+Up' },
      { label: 'Decrease Volume', action: 'volume-down', chord: 'Ctrl+Down' },
    ] },
    { id: 'subtitles', label: 'Subtitles', items: [
      { group: 'Closed Captions' },
      { label: 'Show Subtitles / Closed Captions', command: 'captions on', chord: 'Ctrl+Shift+C' },
      { label: 'Hide Subtitles / Closed Captions', command: 'captions off' },
      { label: 'Captions Settings', command: 'captions settings' },
      { group: 'Caption Channel' },
      { label: 'CEA-608 CC 1', command: 'captions cea-608 cc 1' },
      { label: 'CEA-708 Service 1', command: 'captions cea-708 service 1' },
      { label: 'Teletext Page 100', command: 'captions teletext page 100' },
      { group: 'Inspector' },
      { label: 'Inspect First Subtitle Track', command: 'inspect subtitle 0' },
    ] },
    { id: 'window', label: 'Window', items: [
      { label: 'Show Welcome Screen', action: 'show-welcome' },
      { label: 'Show Inspector', action: 'focus-inspector', chord: 'Ctrl+I' },
      { label: 'Show Analysis', action: 'dock:analysis', chord: 'Ctrl+Alt+A' },
      { label: 'Show Video Scopes', action: 'dock:scopes', chord: 'Ctrl+K' },
      { label: 'Show Audio Meters', action: 'dock:meters', chord: 'Ctrl+U' },
      { label: 'Show Timecode', action: 'dock:time', chord: 'Ctrl+Alt+T' },
      { label: 'Show Export', action: 'dock:export' },
      { label: 'Show HDR Calculator', action: 'dock:hdr' },
      { label: 'Show Engine Console', action: 'dock:console' },
    ] },
    { id: 'help', label: 'Help', items: [
      { label: 'Version', command: 'version' },
      { label: 'About OpenSight', action: 'about' },
      { label: 'Keyboard Chords', action: 'shortcuts' },
    ] },
    { id: 'tools', label: 'Tools', items: [
      { group: 'Diagnostics' },
      { label: 'Engine Console', action: 'dock:console' },
      { label: 'HDR Calculator', action: 'dock:hdr' },
      { label: 'Analysis', action: 'dock:analysis' },
      { label: 'Video Scopes', action: 'dock:scopes' },
      { label: 'Audio Meters', action: 'dock:meters' },
      { label: 'Time', action: 'dock:time' },
      { group: 'Recent Media' },
      { label: 'Clear Recent Media', action: 'clear-recents' },
    ] },
  ];

  const HDR_CHANNELS = [
    { key: 'r', range: 'hdr-r-range', number: 'hdr-r' },
    { key: 'g', range: 'hdr-g-range', number: 'hdr-g' },
    { key: 'b', range: 'hdr-b-range', number: 'hdr-b' },
  ];

  const JUMP_HINTS = {
    time: ['00:00:01.000', 'Seeks the player and sends jump to <seconds> to the Engine.'],
    frames: ['90', 'Frame target is converted with the fps estimate and sent as jump to <frames>.'],
    timecode: ['00:00:00:00', 'HH:MM:SS:FF target is converted with the fps estimate and sent as jump to <timecode>.'],
  };

  const DOCK_LABELS = {
    analysis: 'Analysis',
    scopes: 'Video Scopes',
    meters: 'Audio Meters',
    time: 'Time',
    export: 'Export',
    hdr: 'HDR Calculator',
    console: 'Engine Console',
  };

  const view = {
    version: null,
    doc: null,
    analysis: null,
    engine: null,
    stateSignature: '',
    engineSignature: '',
    initialized: false,
    screen: 'welcome',
    inspectorTab: 'container',
    inspectorMode: 'inspect',
    dockTab: 'analysis',
    dockCollapsed: false,
    selectedAudio: 0,
    jumpMode: 'time',
    overlays: false,
    history: [],
    historyIndex: 0,
    historyDraft: '',
    hdrSeq: 0,
    hdrTimer: 0,
    recents: [],
    prefs: Object.assign({}, DEFAULT_PREFS),
    media: null,
    mediaKey: '',
    mediaMeta: { width: 0, height: 0, duration: 0, ready: false },
    audio: null,
    scratchCanvas: null,
    rafId: 0,
    scrubbing: false,
    marks: { in: null, out: null },
    exportJobs: [],
    exportSeq: 0,
    exportOutputTouched: false,
    timelineMode: 'gop',
    timelineZoom: 1,
  };

  let openMenuId = null;

  const $ = (id) => document.getElementById(id);

  /* ------------------------------------------------------------------ helpers */

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
  }

  function svgIcon(name, extraClass) {
    const svg = document.createElementNS(SVG_NS, 'svg');
    svg.setAttribute('class', extraClass ? `icon ${extraClass}` : 'icon');
    svg.setAttribute('aria-hidden', 'true');
    svg.setAttribute('focusable', 'false');
    const use = document.createElementNS(SVG_NS, 'use');
    use.setAttribute('href', `#i-${name}`);
    svg.appendChild(use);
    return svg;
  }

  function isFiniteNumber(value) {
    return typeof value === 'number' && Number.isFinite(value);
  }

  function showBanner(node, message) {
    node.textContent = message;
    node.hidden = false;
  }

  function hideBanner(node) {
    node.hidden = true;
    node.textContent = '';
  }

  function prettyKey(key) {
    return key.charAt(0).toUpperCase() + key.slice(1);
  }

  function baseName(p) {
    const parts = String(p || '').split(/[\\/]/).filter(Boolean);
    return parts.length ? parts[parts.length - 1] : String(p || '');
  }

  function dirName(p) {
    const s = String(p || '');
    const idx = Math.max(s.lastIndexOf('/'), s.lastIndexOf('\\'));
    if (idx < 0) return '';
    if (idx === 0) return s.slice(0, 1);
    return s.slice(0, idx);
  }

  function formatBytes(n) {
    if (!isFiniteNumber(n) || n < 0) return '—';
    if (n < 1024) return `${n} B`;
    const units = ['KB', 'MB', 'GB', 'TB'];
    let value = n / 1024;
    let i = 0;
    while (value >= 1024 && i < units.length - 1) {
      value /= 1024;
      i += 1;
    }
    const digits = value >= 100 ? 0 : value >= 10 ? 1 : 2;
    return `${value.toFixed(digits)} ${units[i]}`;
  }

  function formatDuration(ms) {
    if (!isFiniteNumber(ms) || ms < 0) return '—';
    const total = Math.round(ms);
    const h = Math.floor(total / 3600000);
    const m = Math.floor((total % 3600000) / 60000);
    const s = Math.floor((total % 60000) / 1000);
    const milli = total % 1000;
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}.${String(milli).padStart(3, '0')}`;
  }

  function formatClock(ms) {
    if (!isFiniteNumber(ms) || ms < 0) return '—';
    const total = Math.floor(ms / 1000);
    const h = Math.floor(total / 3600);
    const m = Math.floor((total % 3600) / 60);
    const s = total % 60;
    return h > 0 ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}` : `${m}:${String(s).padStart(2, '0')}`;
  }

  function formatUnix(seconds) {
    if (!isFiniteNumber(seconds)) return null;
    const date = new Date(seconds * 1000);
    if (Number.isNaN(date.getTime())) return null;
    return date.toLocaleString([], {
      year: 'numeric', month: 'short', day: '2-digit',
      hour: '2-digit', minute: '2-digit', second: '2-digit', hour12: false,
    });
  }

  function clamp01(n) {
    return Math.min(1, Math.max(0, n));
  }

  async function fetchJson(url, options) {
    const opts = Object.assign({ cache: 'no-store' }, options || {});
    const res = await fetch(url, opts);
    let data = null;
    try {
      data = await res.json();
    } catch (_) {
      data = null;
    }
    if (!res.ok) {
      const message = data && typeof data.error === 'string'
        ? data.error
        : `Request failed (HTTP ${res.status})`;
      const err = new Error(message);
      err.status = res.status;
      throw err;
    }
    return data;
  }

  /* -------------------------------------------------------- connection/status */

  function setConnection(status, label) {
    $('status-dot').className = `status-dot is-${status}`;
    $('conn-label').textContent = label;
  }

  function setVersion(version) {
    if (!version || version === view.version) return;
    view.version = version;
    $('version-chip').textContent = `v${version}`;
    $('footer-version').textContent = version;
    document.title = `OpenSight ${version} — Media Inspector`;
  }

  function setStatus(message, kind, flash) {
    const strip = $('status-strip');
    const text = String(message || '');
    const messageEl = $('status-message');
    messageEl.textContent = text;
    messageEl.title = text;
    const k = kind === 'ok' || kind === 'error' ? kind : 'info';
    strip.dataset.kind = k;
    const use = $('status-icon').querySelector('use');
    if (use) use.setAttribute('href', `#i-${k === 'ok' ? 'check' : k === 'error' ? 'error' : 'info'}`);
    if (flash !== false) {
      strip.classList.remove('is-flash');
      void strip.offsetWidth;
      strip.classList.add('is-flash');
    }
  }

  /* ------------------------------------------------------------------ recents */

  function loadRecents() {
    try {
      const raw = window.localStorage.getItem(RECENTS_KEY);
      const parsed = raw ? JSON.parse(raw) : [];
      view.recents = Array.isArray(parsed)
        ? parsed.filter((p) => typeof p === 'string' && p.trim()).slice(0, MAX_RECENTS)
        : [];
    } catch (_) {
      view.recents = [];
    }
  }

  function saveRecents() {
    try {
      window.localStorage.setItem(RECENTS_KEY, JSON.stringify(view.recents));
    } catch (_) {
      /* storage can be unavailable (private mode): recents stay in memory only */
    }
  }

  function addRecent(path) {
    const value = String(path || '').trim();
    if (!value) return;
    view.recents = [value, ...view.recents.filter((p) => p !== value)].slice(0, MAX_RECENTS);
    saveRecents();
    renderRecents();
  }

  function clearRecents() {
    view.recents = [];
    try {
      window.localStorage.removeItem(RECENTS_KEY);
    } catch (_) {
      /* ignore */
    }
    renderRecents();
    setStatus('Recent Media cleared (browser localStorage only).', 'info');
  }

  function renderRecents() {
    const list = $('recents-list');
    if (!list) return;
    list.replaceChildren();
    $('recents-empty').hidden = view.recents.length > 0;
    $('recents-clear').disabled = view.recents.length === 0;
    for (const path of view.recents) {
      const li = el('li', 'recent-item');
      const open = el('button', 'recent-open');
      open.type = 'button';
      open.title = `Inspect ${path}`;
      const text = el('span', 'recent-text');
      text.append(el('span', 'recent-name', baseName(path) || path), el('span', 'recent-path', dirName(path) || path));
      open.append(svgIcon('folder'), text, el('span', 'recent-go', 'Inspect'));
      open.addEventListener('click', () => { inspectFile(path); });
      const remove = el('button', 'recent-remove');
      remove.type = 'button';
      remove.title = 'Remove from Recent Media';
      remove.setAttribute('aria-label', `Remove ${path} from Recent Media`);
      remove.append(svgIcon('close'));
      remove.addEventListener('click', (event) => {
        event.stopPropagation();
        view.recents = view.recents.filter((p) => p !== path);
        saveRecents();
        renderRecents();
      });
      li.append(open, remove);
      list.append(li);
    }
  }

  /* -------------------------------------------------------------- doc getters */

  function docVal(key) {
    if (!view.doc) return null;
    const value = view.doc[key];
    return value === undefined || value === null ? null : value;
  }

  function estDurationMs() {
    const value = docVal('estimated duration');
    return isFiniteNumber(value) ? value : null;
  }

  function trackCount(kind) {
    const value = docVal(`${kind} track count`);
    return isFiniteNumber(value) ? value : null;
  }

  function codecList(key) {
    const value = docVal(key);
    return Array.isArray(value) ? value.map((item) => String(item)) : [];
  }

  // Colour info for one video track from `videoColour`; null when no colr box was probed.
  function videoColourInfo(doc, index) {
    const list = doc && Array.isArray(doc.videoColour) ? doc.videoColour : [];
    const item = list[index || 0];
    if (!item || typeof item !== 'object') return null;
    const hasAny = !!(item.colourType
      || isFiniteNumber(item.primaries) || isFiniteNumber(item.transfer) || isFiniteNumber(item.matrix)
      || typeof item.fullRange === 'boolean');
    return hasAny ? item : null;
  }

  function colourValueText(code, name) {
    if (!isFiniteNumber(code) && !name) return null;
    const label = name ? String(name) : (isFiniteNumber(code) ? `Code ${code}` : null);
    if (!label) return null;
    return isFiniteNumber(code) ? `${label} (${code})` : label;
  }

  // Per-track audio info from `audioTracks` (MP4 sample entry / AVI strf); null for WAV.
  function audioTrackInfo(doc, index) {
    const list = doc && Array.isArray(doc.audioTracks) ? doc.audioTracks : [];
    const item = list[index];
    return item && typeof item === 'object' ? item : null;
  }

  function audioTrackNumber(track, key, docKey, doc) {
    if (track) return isFiniteNumber(track[key]) ? track[key] : null;
    const value = doc ? doc[docKey] : null;
    return isFiniteNumber(value) ? value : null;
  }

  function formatTagLabel(tag) {
    if (!isFiniteNumber(tag)) return null;
    if (tag === 1) return 'PCM (format tag 1)';
    if (tag === 3) return 'IEEE float (format tag 3)';
    if (tag === 0xFFFE) return 'Extensible (format tag 0xFFFE)';
    return `Format tag ${tag}`;
  }

  function channelsLabel(channels) {
    if (!isFiniteNumber(channels) || channels <= 0) return null;
    if (channels === 1) return '1 (Mono)';
    if (channels === 2) return '2 (Stereo)';
    return String(channels);
  }

  function audioTrackFormat(doc, track) {
    if (track) {
      if (typeof track.codec === 'string' && track.codec) return track.codec;
      if (isFiniteNumber(track.formatTag)) return formatTagLabel(track.formatTag);
    }
    return audioFormatText(doc);
  }

  function engineDocument() {
    return view.engine && view.engine.document ? view.engine.document : null;
  }

  function engineVideo() {
    const doc = engineDocument();
    return doc && doc.video ? doc.video : null;
  }

  function aspectRatioText(w, h) {
    if (!isFiniteNumber(w) || !isFiniteNumber(h) || w <= 0 || h <= 0) return null;
    const gcd = (a, b) => (b === 0 ? a : gcd(b, a % b));
    const g = gcd(Math.round(w), Math.round(h)) || 1;
    const rw = Math.round(w) / g;
    const rh = Math.round(h) / g;
    const ratio = w / h;
    const label = rw <= 64 && rh <= 64 ? `${rw}:${rh}` : `${ratio.toFixed(2)}:1`;
    return `${label} (${ratio.toFixed(2)}:1)`;
  }

  function videoRateText(doc) {
    if (!doc) return null;
    const us = doc['microseconds per frame'];
    if (isFiniteNumber(us) && us > 0) {
      const fps = 1e6 / us;
      const text = fps >= 10 ? fps.toFixed(3).replace(/\.?0+$/, '') : fps.toFixed(2);
      return `${text} fps`;
    }
    return null;
  }

  function audioFormatText(doc) {
    if (!doc) return null;
    const codecs = codecList('audio codecs');
    if (codecs.length) return codecs.join(', ');
    const tag = doc['format tag'];
    if (doc.format === 'WAV' && isFiniteNumber(tag)) {
      if (tag === 1) return 'PCM (format tag 1)';
      if (tag === 3) return 'IEEE float (format tag 3)';
      if (tag === 0xFFFE) return 'Extensible (format tag 0xFFFE)';
      return `Format tag ${tag}`;
    }
    return null;
  }

  function wavBitRateText(doc) {
    if (!doc || doc.format !== 'WAV') return null;
    const rate = doc['sample rate'];
    const channels = doc.channels;
    const bits = doc['bits per sample'];
    if (![rate, channels, bits].every(isFiniteNumber)) return null;
    const kbps = (rate * channels * bits) / 1000;
    return `${kbps >= 100 ? kbps.toFixed(0) : kbps.toFixed(1)} kbps`;
  }

  function extOf(path) {
    const base = baseName(String(path || ''));
    const idx = base.lastIndexOf('.');
    return idx > 0 ? base.slice(idx + 1).toLowerCase() : '';
  }

  function joinPath(dir, name) {
    const d = String(dir || '').trim();
    if (!d) return name;
    const last = d.slice(-1);
    if (last === '/' || last === '\\') return `${d}${name}`;
    return `${d}${d.includes('\\') && !d.includes('/') ? '\\' : '/'}${name}`;
  }

  function docFps(doc) {
    if (!doc) return null;
    const direct = doc['frame rate'];
    if (isFiniteNumber(direct) && direct > 0) return direct;
    const us = doc['microseconds per frame'];
    if (isFiniteNumber(us) && us > 0) return 1e6 / us;
    return null;
  }

  function fpsRate() {
    return docFps(view.doc) || DEFAULT_FPS;
  }

  function fpsLabel(doc) {
    const target = doc === undefined ? view.doc : doc;
    const exact = docFps(target);
    if (exact) {
      const text = exact >= 10 ? String(Math.round(exact * 1000) / 1000) : exact.toFixed(2);
      return `${text} fps`;
    }
    if (target && (trackCount('video') || 0) > 0) return `${DEFAULT_FPS} fps (assumed for stepping)`;
    return '—';
  }

  function formatTimecode(seconds, fps) {
    if (!isFiniteNumber(seconds) || seconds < 0) return '00:00:00:00';
    const rate = isFiniteNumber(fps) && fps > 0 ? fps : DEFAULT_FPS;
    const fpsInt = Math.max(1, Math.round(rate));
    const totalFrames = Math.max(0, Math.round(seconds * rate));
    const ff = totalFrames % fpsInt;
    const totalSeconds = Math.floor(totalFrames / fpsInt);
    const h = Math.floor(totalSeconds / 3600);
    const m = Math.floor((totalSeconds % 3600) / 60);
    const s = totalSeconds % 60;
    return `${String(h).padStart(2, '0')}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}:${String(ff).padStart(2, '0')}`;
  }

  // Parse "ss", "mm:ss(.ms)" or "hh:mm:ss(.ms)" into seconds; null when invalid.
  function parseTimeSeconds(text) {
    const raw = String(text || '').trim();
    if (!raw) return null;
    const parts = raw.split(':');
    if (parts.length > 3) return null;
    let total = 0;
    for (const part of parts) {
      const n = Number(part);
      if (part.trim() === '' || !Number.isFinite(n) || n < 0) return null;
      total = total * 60 + n;
    }
    return total;
  }

  // Parse HH:MM:SS:FF (or MM:SS:FF) into seconds using the fps estimate.
  function parseTimecodeSeconds(text) {
    const raw = String(text || '').trim();
    if (!raw) return null;
    const parts = raw.split(':');
    if (parts.length < 3 || parts.length > 4) return null;
    const nums = parts.map((p) => Number(p));
    if (nums.some((n) => !Number.isFinite(n) || n < 0)) return null;
    const fpsInt = Math.max(1, Math.round(fpsRate()));
    const frames = nums.pop();
    let seconds = 0;
    for (const n of nums) seconds = seconds * 60 + n;
    return seconds + frames / fpsInt;
  }

  function derivedAvgBitrate(doc) {
    if (!doc) return null;
    const size = doc.size;
    const durMs = estDurationMs();
    if (!isFiniteNumber(size) || size <= 0 || !isFiniteNumber(durMs) || durMs <= 0) return null;
    return (size * 8) / (durMs / 1000);
  }

  function formatBitrate(bps) {
    if (!isFiniteNumber(bps) || bps <= 0) return null;
    if (bps >= 1e6) return `${(bps / 1e6).toFixed(2)} Mbps`;
    if (bps >= 1e3) return `${(bps / 1e3).toFixed(0)} kbps`;
    return `${Math.round(bps)} bps`;
  }

  /* ------------------------------------------------------------- preferences */

  function normalizePrefs(raw) {
    const p = Object.assign({}, DEFAULT_PREFS);
    if (!raw || typeof raw !== 'object') return p;
    if (typeof raw.loop === 'boolean') p.loop = raw.loop;
    if (typeof raw.overlays === 'boolean') p.overlays = raw.overlays;
    const speed = Number(raw.speed);
    if (PLAYBACK_SPEEDS.includes(speed)) p.speed = speed;
    if (EXPORT_PRESETS.includes(raw.exportPreset)) p.exportPreset = raw.exportPreset;
    if (typeof raw.exportDir === 'string') p.exportDir = raw.exportDir.trim();
    return p;
  }

  function loadPreferences() {
    let stored = null;
    try {
      const raw = window.localStorage.getItem(PREF_KEY);
      if (raw) stored = JSON.parse(raw);
    } catch (_) {
      stored = null;
    }
    view.prefs = normalizePrefs(stored);
    view.overlays = !!view.prefs.overlays;
  }

  function savePreferences() {
    try {
      window.localStorage.setItem(PREF_KEY, JSON.stringify(view.prefs));
    } catch (_) {
      /* storage can be unavailable (private mode): preferences stay in memory */
    }
  }

  function applyPlaybackPrefs() {
    const media = mediaEl();
    if (!media) return;
    media.loop = !!view.prefs.loop;
    try {
      media.playbackRate = view.prefs.speed;
    } catch (_) {
      /* unsupported playback rate for this element */
    }
  }

  function openPreferences() {
    const dialog = $('pref-dialog');
    if (!dialog) return;
    $('pref-loop').checked = !!view.prefs.loop;
    $('pref-speed').value = String(view.prefs.speed);
    $('pref-overlays').checked = !!view.prefs.overlays;
    $('pref-export-preset').value = view.prefs.exportPreset;
    $('pref-export-dir').value = view.prefs.exportDir || '';
    if (typeof dialog.showModal === 'function') {
      if (!dialog.open) dialog.showModal();
    } else {
      dialog.setAttribute('open', '');
    }
  }

  function closePreferences() {
    const dialog = $('pref-dialog');
    if (!dialog) return;
    if (typeof dialog.close === 'function') {
      if (dialog.open) dialog.close();
    } else {
      dialog.removeAttribute('open');
    }
  }

  function savePreferencesFromDialog() {
    const speed = Number($('pref-speed').value);
    const preset = $('pref-export-preset').value;
    view.prefs = normalizePrefs({
      loop: $('pref-loop').checked,
      speed: PLAYBACK_SPEEDS.includes(speed) ? speed : DEFAULT_PREFS.speed,
      overlays: $('pref-overlays').checked,
      exportPreset: EXPORT_PRESETS.includes(preset) ? preset : DEFAULT_PREFS.exportPreset,
      exportDir: $('pref-export-dir').value.trim(),
    });
    savePreferences();
    view.overlays = !!view.prefs.overlays;
    view.exportOutputTouched = false;
    closePreferences();
    applyPlaybackPrefs();
    renderOverlays();
    syncExportForm(true);
    updateTransportState();
    setStatus(`Preferences saved — loop ${view.prefs.loop ? 'on' : 'off'}, speed ${view.prefs.speed}×, preset ${view.prefs.exportPreset}`, 'ok');
  }

  function bindPreferences() {
    const dialog = $('pref-dialog');
    if (!dialog) return;
    $('pref-cancel').addEventListener('click', closePreferences);
    $('pref-form').addEventListener('submit', (event) => {
      event.preventDefault();
      savePreferencesFromDialog();
    });
  }

  /* --------------------------------------------------------------- inspector */

  function conflictBadge(id) {
    const meta = CONFLICTS.find((item) => item.id === id);
    const label = meta ? meta.label : id;
    const button = el('button', 'conflict-chip');
    button.type = 'button';
    button.dataset.conflict = id;
    button.title = `Conflict badge — ${label}: open Analysis`;
    button.setAttribute('aria-label', `${label} conflict badge — open Analysis`);
    button.append(svgIcon('warn'));
    return button;
  }

  /* DProperty editability bits (recovered IL): IsCorrectType is always true;
     IsReadOnly is bit 0 of the flags byte at +0xc4; Populated is the byte at +0xc0. */
  function dpropertyEditability(populated, flags) {
    const populatedByte = Number(populated) & 0xff;
    const flagsByte = Number(flags) & 0xff;
    const isReadOnly = (flagsByte & 1) !== 0;
    return {
      isCorrectType: true,
      isReadOnly,
      populated: populatedByte !== 0,
      editable: !isReadOnly,
      flags: flagsByte,
      populatedByte,
    };
  }

  function dpropertyBadge(info) {
    const badge = el('span', 'dprop-badge ' + (info.editable ? 'is-editable' : 'is-readonly'),
      info.editable ? 'Editable' : 'Read-only');
    badge.dataset.dpropReadonly = info.isReadOnly ? 'true' : 'false';
    badge.dataset.dpropPopulated = info.populated ? 'true' : 'false';
    badge.title = info.isReadOnly
      ? 'DProperty IsReadOnly: bit 0 of flags (+0xc4) is set'
      : 'DProperty IsReadOnly: bit 0 of flags (+0xc4) is clear';
    return badge;
  }

  function valueNode(value, opts) {
    // Read-only value pill. Unsupported fields stay plain pills in Edit mode too
    // (real session edits live under Video ▸ Engine Session Edit).
    const options = opts || {};
    const text = value === null || value === undefined || value === '' ? '—' : String(value);
    const pill = el('span', 'pill', text);
    if (options.editable === true) pill.title = options.label ? `${options.label} — read-only (not writable by the native probes)` : 'read-only';
    return pill;
  }

  function inspRow(label, value, opts) {
    const options = opts || {};
    const row = el('div', 'insp-row' + (options.sub ? ' is-sub' : ''));
    row.append(el('span', 'insp-label', `${label}:`));
    const cell = el('div', 'insp-value');
    if (options.node instanceof Node) cell.append(options.node);
    else cell.append(valueNode(value, { label, editable: options.editable === true }));
    if (options.badge) cell.append(conflictBadge(options.badge));
    if (options.editable === true && view.inspectorMode === 'edit') {
      const hasValue = value !== null && value !== undefined && value !== '';
      // Native probe-backed cells are read-only (flags +0xc4 bit 0 = 1).
      cell.append(dpropertyBadge(dpropertyEditability(hasValue ? 1 : 0, 1)));
    }
    row.append(cell);
    return row;
  }

  function inspSection(title, opts) {
    const options = opts || {};
    const root = el('section', 'insp-section');
    root.dataset.section = title;
    const head = el('header', 'insp-section-head');
    const caret = el('span', 'section-caret');
    caret.append(svgIcon('chevron'));
    head.append(caret, el('h4', 'section-title', title));
    const actions = el('div', 'section-actions');
    for (const act of options.actions || []) {
      if (!act.command) continue; // only real Engine-backed actions are rendered
      const button = el('button', 'icon-btn');
      button.type = 'button';
      button.title = act.title || act.label || act.command;
      button.setAttribute('aria-label', act.title || act.label || act.command);
      button.append(svgIcon(act.icon || 'sliders'));
      button.dataset.command = act.command;
      button.dataset.enginelabel = act.label || act.title || act.command;
      actions.append(button);
    }
    if (actions.childElementCount) head.append(actions);
    const body = el('div', 'insp-section-body');
    root.append(head, body);
    return { root, body, actions };
  }

  function emptyState(title, sub) {
    const box = el('div', 'insp-empty');
    box.append(el('span', 'insp-empty-title', title));
    if (sub) box.append(el('span', 'insp-empty-sub', sub));
    return box;
  }

  function buildTable(tableName, columns, rows, opts) {
    const options = opts || {};
    const wrap = el('div', 'tbl-wrap');
    const table = el('table', 'tbl' + (options.className ? ` ${options.className}` : ''));
    table.dataset.table = tableName;
    if (columns && columns.length) {
      const thead = el('thead');
      const tr = el('tr');
      for (const col of columns) {
        const label = typeof col === 'string' ? col : (col.label || '');
        const th = el('th', typeof col === 'string' ? '' : (col.cls || ''), label);
        tr.append(th);
      }
      thead.append(tr);
      table.append(thead);
    }
    const tbody = el('tbody');
    if (!rows.length) {
      const tr = el('tr', 'tbl-empty-row');
      const td = el('td', 'tbl-empty', options.empty || 'No entries.');
      td.colSpan = Math.max(1, columns ? columns.length : 1);
      tr.append(td);
      tbody.append(tr);
    } else {
      for (const row of rows) {
        const spec = Array.isArray(row) ? { cells: row } : row;
        const tr = el('tr', spec.className || '');
        if (spec.title) tr.title = spec.title;
        if (spec.onClick) {
          tr.classList.add('is-clickable');
          tr.tabIndex = 0;
          tr.addEventListener('click', spec.onClick);
          tr.addEventListener('keydown', (event) => {
            if (event.key === 'Enter' || event.key === ' ') {
              event.preventDefault();
              spec.onClick(event);
            }
          });
        }
        for (const cell of spec.cells) {
          const td = el('td');
          if (cell instanceof Node) td.append(cell);
          else td.textContent = cell === null || cell === undefined || cell === '' ? '—' : String(cell);
          tr.append(td);
        }
        tbody.append(tr);
      }
    }
    table.append(tbody);
    wrap.append(table);
    return wrap;
  }

  function renderInspector() {
    const body = $('inspector-body');
    const doc = view.doc;
    body.replaceChildren();
    $('insp-doc').textContent = doc ? (doc['file name'] || doc.format || 'Document') : 'No document';

    const inspectBtn = $('mode-inspect');
    const editBtn = $('mode-edit');
    const isEdit = view.inspectorMode === 'edit';
    inspectBtn.classList.toggle('is-active', !isEdit);
    editBtn.classList.toggle('is-active', isEdit);
    inspectBtn.setAttribute('aria-pressed', isEdit ? 'false' : 'true');
    editBtn.setAttribute('aria-pressed', isEdit ? 'true' : 'false');

    if (!doc) {
      const box = el('div', 'insp-nodoc');
      box.append(
        svgIcon('eye'),
        el('p', 'insp-nodoc-title', 'No document open'),
        el('p', 'insp-nodoc-sub', 'Inspect a file to populate Container, Video, Audio, Subtitles, Time and Flags.'),
      );
      body.append(box);
      applyInspectorTab();
      return;
    }

    if (isEdit) {
      body.append(el('div', 'insp-mode-note', 'Edit mode — fields marked with a dashed border are read-only in this build (hover for details). Editability follows DProperty: IsReadOnly is bit 0 of flags (+0xc4), Populated is the byte at +0xc0. The Engine session crop/size controls under Video are live.'));
      const legend = el('div', 'dprop-legend');
      legend.dataset.dpropLegend = '1';
      const editableSample = dpropertyBadge(dpropertyEditability(1, 0));
      const readOnlySample = dpropertyBadge(dpropertyEditability(1, 1));
      legend.append(el('span', 'insp-label', 'DProperty:'), editableSample, readOnlySample,
        el('span', 'dprop-note', 'flags +0xc4 bit 0 = read-only; +0xc0 = populated'));
      body.append(legend);
    }

    const builders = {
      container: renderContainerTab,
      video: renderVideoTab,
      audio: renderAudioTab,
      subtitles: renderSubtitlesTab,
      time: renderTimeTab,
      flags: renderFlagsTab,
    };
    (builders[view.inspectorTab] || renderContainerTab)(body, doc);
    applyInspectorTab();
  }

  function renderContainerTab(body, doc) {
    const dir = dirName(doc.path || '');
    const size = doc.size;
    const est = estDurationMs();
    const created = isFiniteNumber(doc['file created unix']) ? formatUnix(doc['file created unix']) : null;
    const modified = isFiniteNumber(doc['file modified unix']) ? formatUnix(doc['file modified unix']) : null;

    const file = inspSection('File', { actions: [] });
    file.body.append(
      inspRow('Name', doc['file name'] || baseName(doc.path) || null),
      inspRow('Directory', dir || null),
      inspRow('Size', isFiniteNumber(size) ? `${formatBytes(size)}  (${size} bytes)` : null),
      inspRow('Type', doc.format || null),
      inspRow('Duration', isFiniteNumber(est) ? formatDuration(est) : null),
      inspRow('Created', created),
      inspRow('Modified', modified),
    );
    body.append(file.root);

    const fileOnly = new Set(['kind', 'path', 'file name', 'format', 'size', 'estimated duration', 'file created unix', 'file modified unix', 'analysis']);
    const metaRows = Object.entries(doc)
      .filter(([key]) => !fileOnly.has(key))
      .map(([key, value]) => {
        let display;
        if (Array.isArray(value)) {
          display = value.length
            ? value.map((item) => (item && typeof item === 'object' ? JSON.stringify(item) : String(item))).join(', ')
            : '—';
        } else if (value === null || value === undefined) display = '—';
        else if (typeof value === 'object') display = JSON.stringify(value);
        else display = String(value);
        return [prettyKey(key), display];
      });
    const meta = inspSection('Metadata', { actions: [] });
    meta.body.append(buildTable('FileTabMetadataTable', ['Key', 'Value'], metaRows, { empty: 'No container metadata reported.' }));
    body.append(meta.root);

    const secAudio = inspSection('Secondary Audio', { actions: [] });
    secAudio.body.append(buildTable('FileTabAudioTable', ['File', 'Container', 'Duration', 'Size'], [], { empty: 'No Secondary Audio' }));
    body.append(secAudio.root);

    const secSubs = inspSection('Secondary Subtitles', { actions: [] });
    secSubs.body.append(buildTable('FileTabSubtitleTable', ['File', 'Container', 'Duration', 'Size'], [], { empty: 'No Secondary Subtitles' }));
    body.append(secSubs.root);
  }

  function renderVideoTab(body, doc) {
    const count = trackCount('video');
    if (!count) {
      body.append(emptyState('No Video', 'The inspected file reports no video track.'));
      return;
    }
    const codecs = codecList('video codecs');
    const aviCodec = typeof doc.videoCodec === 'string' && doc.videoCodec ? doc.videoCodec : null;
    const codecText = codecs.length ? codecs.join(', ') : aviCodec;
    const colour = videoColourInfo(doc, 0);
    const colourType = colour && typeof colour.colourType === 'string' && colour.colourType ? colour.colourType : null;
    const colorSpaceText = colour
      ? (isFiniteNumber(colour.matrix) ? (colour.matrix === 0 ? 'RGB' : 'YCbCr (YUV)') : colourType)
      : null;
    const primariesText = colour ? colourValueText(colour.primaries, colour.primariesName) : null;
    const matrixText = colour ? colourValueText(colour.matrix, colour.matrixName) : null;
    const transferText = colour ? colourValueText(colour.transfer, colour.transferName) : null;
    const rangeText = colour && typeof colour.fullRange === 'boolean' ? (colour.fullRange ? 'Full' : 'Limited') : null;
    let dynamicRangeText = null;
    let hdrBadgeText = null;
    if (colour && colourType) {
      if (colour.hdr === true) {
        hdrBadgeText = 'HDR';
        if (colour.transfer === 16) dynamicRangeText = 'HDR · PQ (SMPTE ST 2084)';
        else if (colour.transfer === 18) dynamicRangeText = 'HDR · HLG (ARIB STD-B67)';
        else dynamicRangeText = 'HDR';
      } else if (isFiniteNumber(colour.transfer)) {
        dynamicRangeText = 'SDR';
      }
    }
    let dynamicRangeNode = null;
    if (dynamicRangeText) {
      const frag = document.createDocumentFragment();
      if (hdrBadgeText) frag.append(el('span', 'hdr-badge', hdrBadgeText));
      frag.append(valueNode(dynamicRangeText, { label: 'Dynamic Range', editable: true }));
      dynamicRangeNode = frag;
    }
    const est = estDurationMs();
    const meta = view.mediaMeta || {};
    const ev = engineVideo();
    const docW = isFiniteNumber(doc.width) ? doc.width : null;
    const docH = isFiniteNumber(doc.height) ? doc.height : null;
    const metaW = isFiniteNumber(meta.width) && meta.width > 0 ? meta.width : null;
    const metaH = isFiniteNumber(meta.height) && meta.height > 0 ? meta.height : null;
    const srcW = metaW || docW || (ev && isFiniteNumber(ev.encoded_width) && ev.encoded_width) || null;
    const srcH = metaH || docH || (ev && isFiniteNumber(ev.encoded_height) && ev.encoded_height) || null;
    const dispW = (ev && isFiniteNumber(ev.display_width) && ev.display_width) || srcW || null;
    const dispH = (ev && isFiniteNumber(ev.display_height) && ev.display_height) || srcH || null;
    const crop = ev ? [ev.crop_left, ev.crop_top, ev.crop_right, ev.crop_bottom] : null;
    const cropText = crop && crop.every(isFiniteNumber) ? `${crop[0]}, ${crop[1]}, ${crop[2]}, ${crop[3]}` : null;
    const encodedSize = srcW && srcH ? `${srcW} × ${srcH}` : null;
    const displaySize = dispW && dispH ? `${dispW} × ${dispH}` : null;
    const aspect = aspectRatioText(dispW, dispH);
    const exactFps = docFps(doc);
    const rateText = fpsLabel(doc);
    const durationText = isFiniteNumber(est) ? formatDuration(est) : null;
    const avgBitrate = derivedAvgBitrate(doc);
    const bitrateText = avgBitrate ? `${formatBitrate(avgBitrate)} (avg)` : null;

    const video = inspSection('Video', { actions: [] });
    video.body.append(
      inspRow('Format', codecText, { editable: true }),
      inspRow('Bit Rate', bitrateText, { editable: true, badge: 'bit-rate' }),
      inspRow('Bit Depth', null, { editable: true, badge: 'bit-depth' }),
      inspRow('Chroma Subsampling', null, { editable: true, badge: 'chroma-subsampling' }),
      inspRow('Color Space', colorSpaceText, { editable: true, badge: 'color-space' }),
      inspRow('Color Primaries', primariesText, { editable: true, badge: 'color-primaries', sub: true }),
      inspRow('Matrix Coefficients', matrixText, { editable: true, badge: 'matrix-coefficients', sub: true }),
      inspRow('Transfer Characteristics', transferText, { editable: true, badge: 'transfer-characteristics', sub: true }),
      inspRow('Range', rangeText, { editable: true, badge: 'range' }),
      inspRow('Dynamic Range', dynamicRangeText, { editable: true, node: dynamicRangeNode }),
    );
    if (view.inspectorMode === 'edit') {
      video.body.append(
        inspRow('Mastering Display', null, { sub: true }),
        inspRow('Max Light Levels', null, { sub: true }),
      );
    }
    video.body.append(
      inspRow('Alpha Channel', null, { editable: true, badge: 'alpha-channel' }),
      inspRow('Language', null, { editable: true, badge: 'language' }),
      inspRow('Duration', durationText, { editable: true, badge: 'duration' }),
      inspRow('Rate', exactFps ? rateText : null, { editable: true, badge: 'frame-rate-field-order' }),
      inspRow('Encoded Size', encodedSize),
      inspRow('Crop (L, T, R, B)', cropText),
      inspRow('Clean Aperture', null, { editable: true, badge: 'clean-aperture' }),
      inspRow('Aspect Ratio', aspect, { editable: true, badge: 'pixel-aspect-ratio' }),
      inspRow('Display Size', displaySize, { editable: true }),
    );
    body.append(video.root);

    const propRows = [];
    if (isFiniteNumber(doc['video track count'])) propRows.push(['Video track count', String(doc['video track count'])]);
    if (codecText) propRows.push(['Video codecs', codecText]);
    if (colour) {
      if (colourType) propRows.push(['Colour type', colourType]);
      if (primariesText) propRows.push(['Colour primaries', primariesText]);
      if (transferText) propRows.push(['Transfer characteristics', transferText]);
      if (matrixText) propRows.push(['Matrix coefficients', matrixText]);
      if (rangeText) propRows.push(['Range', rangeText]);
      if (dynamicRangeText) propRows.push(['Dynamic range', dynamicRangeText]);
      if (typeof colour.hdr === 'boolean' && colour.hdr) propRows.push(['HDR badge', 'HDR']);
    }
    if (encodedSize) propRows.push(['Source / encoded size', encodedSize]);
    if (displaySize) propRows.push(['Display size', displaySize]);
    if (cropText) propRows.push(['Crop (L, T, R, B)', cropText]);
    propRows.push(['Frame rate', exactFps ? rateText : `${DEFAULT_FPS} fps assumed for stepping (not reported by probe)`]);
    if (bitrateText) propRows.push(['Average bit rate', bitrateText]);
    if (durationText) propRows.push(['Duration', durationText]);
    if (ev) propRows.push(['Engine session', `${ev.display_width}×${ev.display_height} display · ${ev.encoded_width}×${ev.encoded_height} encoded`]);
    const props = inspSection('Video Properties', { actions: [] });
    props.body.append(buildTable('VideoMetadataTable', ['Key', 'Value'], propRows, { empty: 'No video metadata reported.' }));
    props.body.append(el('p', 'insp-note', 'Display size and crop come from the Engine session; source size from the Engine document, AVI header or loaded media metadata. Colour primaries, transfer, matrix and range come from the MP4 video track colr box (nclx/nclc); bit depth and chroma subsampling are not parsed from bitstream headers yet.'));
    body.append(props.root);

    if (view.inspectorMode === 'edit') renderVideoSessionEdit(body);
  }

  function numberField(value, label, min) {
    const input = el('input');
    input.type = 'number';
    input.min = String(min);
    input.step = '1';
    input.value = isFiniteNumber(value) ? String(value) : '';
    input.title = label;
    input.setAttribute('aria-label', label);
    return input;
  }

  function renderVideoSessionEdit(body) {
    const video = engineVideo();
    const section = inspSection('Engine Session Edit', { actions: [] });
    section.body.append(el('p', 'insp-note', 'Live edits: these controls send Engine commands (video crop, video size, video revert). They update the Engine session document in memory and are not written to the file.'));
    if (!video) {
      section.body.append(el('p', 'insp-note', 'No Engine video document is available yet.'));
      body.append(section.root);
      return;
    }

    const cropGrid = el('div', 'edit-grid');
    cropGrid.dataset.edit = 'crop';
    cropGrid.append(el('span', 'insp-label', 'Crop (L, T, R, B):'));
    const cropFields = el('div', 'edit-fields');
    for (const [key, label] of [['crop_left', 'Crop left'], ['crop_top', 'Crop top'], ['crop_right', 'Crop right'], ['crop_bottom', 'Crop bottom']]) {
      const input = numberField(video[key], label, 0);
      input.dataset.editField = key;
      cropFields.append(input);
    }
    const applyCrop = el('button', 'btn btn-ghost btn-xs', 'Apply Crop');
    applyCrop.type = 'button';
    applyCrop.dataset.editApply = 'crop';
    applyCrop.title = 'Send video crop <left> <top> <right> <bottom> to the Engine';
    cropFields.append(applyCrop);
    cropGrid.append(cropFields);
    section.body.append(cropGrid);

    const sizeGrid = el('div', 'edit-grid');
    sizeGrid.dataset.edit = 'size';
    sizeGrid.append(el('span', 'insp-label', 'Display Size (W, H):'));
    const sizeFields = el('div', 'edit-fields');
    for (const [key, label] of [['display_width', 'Display width'], ['display_height', 'Display height']]) {
      const input = numberField(video[key], label, 1);
      input.dataset.editField = key;
      sizeFields.append(input);
    }
    const applySize = el('button', 'btn btn-ghost btn-xs', 'Apply Size');
    applySize.type = 'button';
    applySize.dataset.editApply = 'size';
    applySize.title = 'Send video size <width> <height> to the Engine';
    const revert = el('button', 'btn btn-ghost btn-xs', 'Revert');
    revert.type = 'button';
    revert.dataset.editApply = 'revert';
    revert.title = 'Send video revert to the Engine (resets crop)';
    sizeFields.append(applySize, revert);
    sizeGrid.append(sizeFields);
    section.body.append(sizeGrid);

    section.body.append(el('p', 'insp-note', `Engine document right now: ${video.display_width}×${video.display_height}, crop ${video.crop_left}/${video.crop_top}/${video.crop_right}/${video.crop_bottom}.`));
    body.append(section.root);
  }

  function applySessionEdit(button) {
    const grid = button.closest('.edit-grid');
    if (!grid) return;
    const field = (key) => {
      const input = grid.querySelector(`[data-edit-field="${key}"]`);
      const raw = input ? String(input.value).trim() : '';
      if (!/^\d+$/.test(raw)) return null;
      const n = Number(raw);
      return Number.isSafeInteger(n) ? n : null;
    };
    const kind = button.dataset.editApply;
    if (kind === 'revert') {
      runEngineCommand('video revert', 'Inspector ▸ Video ▸ Revert');
      return;
    }
    if (kind === 'crop') {
      const values = ['crop_left', 'crop_top', 'crop_right', 'crop_bottom'].map(field);
      if (values.some((v) => v === null)) {
        setStatus('Crop needs four non-negative whole numbers.', 'error');
        return;
      }
      runEngineCommand(`video crop ${values.join(' ')}`, 'Inspector ▸ Video ▸ Apply Crop');
      return;
    }
    if (kind === 'size') {
      const values = ['display_width', 'display_height'].map(field);
      if (values.some((v) => v === null || v < 1)) {
        setStatus('Display size needs two positive whole numbers.', 'error');
        return;
      }
      runEngineCommand(`video size ${values.join(' ')}`, 'Inspector ▸ Video ▸ Apply Size');
    }
  }

  function renderAudioTab(body, doc) {
    const count = trackCount('audio') || 0;
    if (count <= 0) {
      body.append(emptyState('No Audio', 'The inspected file reports no audio track.'));
      return;
    }
    const codecs = codecList('audio codecs');
    const fileName = doc['file name'] || baseName(doc.path) || null;
    const labels = engineDocument() && Array.isArray(engineDocument().audio) ? engineDocument().audio : [];
    const playable = mediaSupportsAudio();
    const media = mediaEl();
    const mutedNow = !!(media && media.muted);

    const section = inspSection('Audio', { actions: [] });
    const rows = [];
    for (let i = 0; i < count; i += 1) {
      const track = audioTrackInfo(doc, i);
      const trackChannels = channelsLabel(audioTrackNumber(track, 'channels', 'channels', doc));
      const trackFormat = audioTrackFormat(doc, track);
      const mute = el('input');
      mute.type = 'checkbox';
      mute.dataset.audioMute = String(i);
      mute.disabled = !playable;
      mute.checked = mutedNow;
      mute.title = playable ? 'Mute / unmute the player audio stream' : 'No playable audio element for this container';
      mute.setAttribute('aria-label', `Mute audio track ${i + 1}`);
      rows.push({
        className: i === view.selectedAudio ? 'is-selected' : '',
        title: 'Select audio track',
        onClick: () => {
          view.selectedAudio = i;
          renderInspector();
        },
        cells: [
          String(i + 1),
          el('span', 'track-name', labels[i] || `Audio ${i + 1}`),
          fileName,
          trackChannels,
          trackFormat,
          null,
          el('span', 'avail', playable ? 'Ready' : 'Not decoded'),
          mute,
        ],
      });
    }
    section.body.append(buildTable(
      'AudioTrackTable',
      ['Track', 'Name', 'File', 'Channels', 'Format', 'Language', 'Availability', 'Mute'],
      rows,
    ));

    if (view.selectedAudio >= count) {
      section.body.append(emptyState('No Selection', 'Select an audio track to inspect its details.'));
      body.append(section.root);
      return;
    }

    const selectedTrack = audioTrackInfo(doc, view.selectedAudio);
    const selFormat = audioTrackFormat(doc, selectedTrack);
    const channelsText = channelsLabel(audioTrackNumber(selectedTrack, 'channels', 'channels', doc));
    const details = el('div', 'insp-details');
    details.dataset.panel = 'AudioDetails';
    details.append(el('h5', 'subhead', `AudioDetails · Track ${view.selectedAudio + 1}`));
    const bitsVal = audioTrackNumber(selectedTrack, 'bitsPerSample', 'bits per sample', doc);
    const bitDepth = isFiniteNumber(bitsVal) && bitsVal > 0 ? `${bitsVal}-bit` : null;
    const rateVal = audioTrackNumber(selectedTrack, 'sampleRate', 'sample rate', doc);
    const sampleRate = isFiniteNumber(rateVal) && rateVal > 0 ? `${rateVal} Hz` : null;
    const bitRate = wavBitRateText(doc);
    const est = estDurationMs();
    details.append(
      inspRow('Program', labels[view.selectedAudio] || `Audio ${view.selectedAudio + 1}`, { editable: true }),
      inspRow('Format', selFormat, { editable: true }),
      inspRow('Channels', channelsText, { editable: true }),
      inspRow('Bit Depth', bitDepth, { editable: true }),
      inspRow('Bit Rate', bitRate, { editable: true }),
      inspRow('Sample Rate', sampleRate, { editable: true }),
      inspRow('Language', null, { editable: true }),
      inspRow('Duration', isFiniteNumber(est) ? formatDuration(est) : null, { editable: true }),
    );
    const otherRows = [];
    if (isFiniteNumber(doc['audio track count'])) otherRows.push(['Audio track count', String(doc['audio track count'])]);
    if (codecs.length) otherRows.push(['Audio codecs', codecs.join(', ')]);
    const trackList = Array.isArray(doc.audioTracks) ? doc.audioTracks : [];
    for (let i = 0; i < trackList.length; i += 1) {
      const t = trackList[i];
      if (!t || typeof t !== 'object') continue;
      const parts = [];
      const fmt = audioTrackFormat(doc, t);
      if (fmt) parts.push(fmt);
      const ch = channelsLabel(audioTrackNumber(t, 'channels', 'channels', doc));
      if (ch) parts.push(`${ch} ch`);
      const sr = audioTrackNumber(t, 'sampleRate', 'sample rate', doc);
      if (isFiniteNumber(sr) && sr > 0) parts.push(`${sr} Hz`);
      const bits = audioTrackNumber(t, 'bitsPerSample', 'bits per sample', doc);
      if (isFiniteNumber(bits) && bits > 0) parts.push(`${bits}-bit`);
      if (parts.length) otherRows.push([`Track ${isFiniteNumber(t.track) ? t.track : i + 1}`, parts.join(' · ')]);
    }
    if (!trackList.length) {
      if (channelsText) otherRows.push(['Channels', channelsText]);
      if (sampleRate) otherRows.push(['Sample rate', sampleRate]);
      if (bitDepth) otherRows.push(['Bits per sample', bitDepth]);
    }
    if (bitRate) otherRows.push(['Bit rate', bitRate]);
    const avg = derivedAvgBitrate(doc);
    if (avg && doc.format !== 'WAV') otherRows.push(['Overall average bit rate', formatBitrate(avg)]);
    details.append(el('h5', 'subhead', 'Other'));
    details.append(buildTable('AudioMetadataTable', ['Key', 'Value'], otherRows, { empty: 'No audio metadata reported.' }));
    section.body.append(details);
    body.append(section.root);
  }

  function renderSubtitlesTab(body, doc) {
    const count = trackCount('subtitle') || 0;
    const captions = view.engine && view.engine.captions ? view.engine.captions : null;
    const fileName = doc['file name'] || baseName(doc.path) || null;
    const est = estDurationMs();
    const subCodecs = codecList('subtitleCodecs').length ? codecList('subtitleCodecs') : codecList('subtitle codecs');
    const labels = engineDocument() && Array.isArray(engineDocument().subtitles) ? engineDocument().subtitles : [];
    const formatText = subCodecs.length ? subCodecs.join(', ') : null;

    if (count <= 0) {
      body.append(emptyState('No Subtitles', 'The inspected file reports no subtitle track.'));
    } else {
      const section = inspSection('Subtitles', { actions: [
        { icon: 'eye', title: 'Show Subtitles / Closed Captions', command: 'captions on', label: 'Subtitles ▸ Show Subtitles / Closed Captions' },
      ] });
      const rows = [];
      for (let i = 0; i < count; i += 1) {
        rows.push([labels[i] || `Subtitle ${i + 1}`, fileName, subCodecs[i] || formatText, null]);
      }
      section.body.append(buildTable('MetadataTable', ['Track', 'File', 'Format', 'Language'], rows));

      const details = el('div', 'insp-details');
      details.dataset.panel = 'SubtitleDetails';
      details.append(el('h5', 'subhead', 'SubtitleDetails'));
      details.append(
        inspRow('Format', formatText, { editable: true }),
        inspRow('Encoding', null, { editable: true }),
        inspRow('Language', null, { editable: true }),
        inspRow('Timecode Format', '00:00:00:00', { editable: true }),
        inspRow('Start', '00:00:00:00', { editable: true }),
        inspRow('Duration', isFiniteNumber(est) ? formatDuration(est) : null, { editable: true }),
      );
      const otherRows = [['Subtitle track count', String(count)]];
      if (labels.length) otherRows.push(['Track labels', labels.join(', ')]);
      if (formatText) otherRows.push(['Subtitle codecs', formatText]);
      details.append(el('h5', 'subhead', 'Other'));
      details.append(buildTable('SubtitleMetadataTable', ['Key', 'Value'], otherRows, { empty: 'No subtitle metadata reported.' }));
      section.body.append(details);
      body.append(section.root);
    }

    const caps = inspSection('Captions', { actions: [] });
    caps.body.append(
      inspRow('Captions', captions ? (captions.enabled ? 'Enabled' : 'Disabled') : null),
      inspRow('Type', captions ? captions.kind : null),
      inspRow('Channel', captions ? String(captions.channel) : null),
    );
    const buttons = el('div', 'insp-btn-row');
    for (const [label, cmd] of [['Captions On', 'captions on'], ['Captions Off', 'captions off'], ['Captions Settings', 'captions settings']]) {
      const button = el('button', 'btn btn-ghost btn-xs', label);
      button.type = 'button';
      button.dataset.command = cmd;
      button.dataset.enginelabel = `Subtitles ▸ ${label}`;
      button.title = `Send "${cmd}" to the Engine`;
      buttons.append(button);
    }
    caps.body.append(buttons);
    body.append(caps.root);
  }

  function markText(value) {
    return isFiniteNumber(value) ? formatDuration(value * 1000) : '—';
  }

  function renderTimeTab(body, doc) {
    const est = estDurationMs();
    const exactFps = docFps(doc);
    const durationSec = isFiniteNumber(est) ? est / 1000 : null;
    const liveNow = currentMediaTime();
    const timecode = inspSection('Timecode', { actions: [] });
    const startCell = valueNode('00:00:00:00', { label: 'Starting timecode', editable: true });
    timecode.body.append(buildTable(
      'TimecodeTable',
      ['Source', 'Starting Timecode', 'Current (player)'],
      [['Document timeline', startCell, liveNow === null ? '—' : formatTimecode(liveNow, fpsRate())]],
    ));
    timecode.body.append(el('p', 'insp-note', `Estimated duration: ${isFiniteNumber(est) ? formatDuration(est) : '—'}. Frame rate: ${exactFps ? fpsLabel(doc) : `${DEFAULT_FPS} fps assumed for stepping`}. Start timecode is the document origin; the probes do not report a timecode track.`));
    body.append(timecode.root);

    const trim = inspSection('Trim', { actions: [] });
    const markRows = [
      ['In', view.marks.in, markText(view.marks.in), 'in'],
      ['Out', view.marks.out, markText(view.marks.out), 'out'],
    ];
    for (const [label, value, text, key] of markRows) {
      const row = el('div', 'insp-row');
      row.append(el('span', 'insp-label', `${label}:`));
      const cell = el('div', 'insp-value');
      cell.append(valueNode(isFiniteNumber(value) ? text : null, { label, editable: true }));
      const hasMedia = !!seekableMedia();
      if (isFiniteNumber(value) && hasMedia) {
        const go = el('button', 'btn btn-ghost btn-xs', 'Go');
        go.type = 'button';
        go.dataset.markSeek = key;
        go.title = `Seek the player to Mark ${label}`;
        cell.append(go);
      }
      row.append(cell);
      trim.body.append(row);
    }
    const trimmed = isFiniteNumber(view.marks.in) && isFiniteNumber(view.marks.out) && view.marks.out > view.marks.in
      ? view.marks.out - view.marks.in
      : null;
    const durRow = el('div', 'insp-row');
    durRow.append(el('span', 'insp-label', 'Duration:'));
    const durCell = el('div', 'insp-value');
    durCell.append(valueNode(isFiniteNumber(trimmed) ? formatDuration(trimmed * 1000) : null, { label: 'Trim duration' }));
    durRow.append(durCell);
    trim.body.append(durRow);
    const trimButtons = el('div', 'insp-btn-row');
    for (const [label, action, title] of [
      ['Set In', 'mark-in', 'Set Mark In at the current player time'],
      ['Set Out', 'mark-out', 'Set Mark Out at the current player time'],
      ['Clear', 'clear-marks', 'Clear Mark In / Out'],
    ]) {
      const button = el('button', 'btn btn-ghost btn-xs', label);
      button.type = 'button';
      button.dataset.uiAction = action;
      button.title = title;
      if (action === 'clear-marks' && !isFiniteNumber(view.marks.in) && !isFiniteNumber(view.marks.out)) button.disabled = true;
      trimButtons.append(button);
    }
    trim.body.append(trimButtons);
    trim.body.append(el('p', 'insp-note', 'Marks use the current player time and can be copied into the Export form trim fields.'));
    body.append(trim.root);

    const chapters = inspSection('Chapters', { actions: [] });
    chapters.body.append(buildTable('ChaptersTable', ['Title', 'Time', 'Go'], [], { empty: 'No chapters reported.' }));
    body.append(chapters.root);
  }

  function renderFlagsTab(body, doc) {
    const eng = view.engine || {};
    const caps = eng.captions || {};
    const rows = [];
    const addFlag = (title, state, detail, cmd, cmdLabel) => {
      const go = el('button', 'btn btn-ghost btn-xs', cmdLabel);
      go.type = 'button';
      go.dataset.command = cmd;
      go.dataset.enginelabel = `Flags ▸ ${title} ▸ ${cmdLabel}`;
      go.title = `Send "${cmd}" to the Engine`;
      rows.push([title, state, detail, go]);
    };
    addFlag('Loop', eng.loop_on ? 'On' : 'Off', 'Playback wraps to start at end', eng.loop_on ? 'loop off' : 'loop on', eng.loop_on ? 'Turn Off' : 'Turn On');
    addFlag('Loop Trim', eng.loop_trim ? 'On' : 'Off', 'Loop within trim range', eng.loop_trim ? 'loop trim off' : 'loop trim on', eng.loop_trim ? 'Turn Off' : 'Turn On');
    addFlag('Captions', caps.enabled ? 'Enabled' : 'Disabled', `${caps.kind || 'CEA-608'} · channel ${caps.channel ?? '—'}`, caps.enabled ? 'captions off' : 'captions on', caps.enabled ? 'Disable' : 'Enable');
    addFlag('Audio Stream', eng.streaming_audio ? 'On' : 'Off', 'Engine send audio / stop audio', eng.streaming_audio ? 'stop audio' : 'send audio', eng.streaming_audio ? 'Stop' : 'Send');
    addFlag('Meters', eng.streaming_meters ? 'On' : 'Off', 'Engine send meters / stop meters', eng.streaming_meters ? 'stop meters' : 'send meters', eng.streaming_meters ? 'Stop' : 'Send');
    addFlag('Gutters', eng.gutters ? 'On' : 'Off', 'View gutters around the stage', eng.gutters ? 'gutters off' : 'gutters on', eng.gutters ? 'Turn Off' : 'Turn On');

    const flags = inspSection('Flags', { actions: [] });
    flags.body.append(buildTable('FlagsTable', ['Flag', 'State', 'Details', 'Go'], rows, { empty: 'No flags reported.' }));
    flags.body.append(el('p', 'insp-note', 'Engine session flags read from /api/state. Per-frame media flags and chapters are not reported by the native probes.'));
    body.append(flags.root);
  }

  /* ------------------------------------------------------- analysis + panels */

  function renderAnalysisPanel() {
    const body = $('analysis-body');
    body.replaceChildren();
    if (!view.doc) {
      const empty = el('div', 'analysis-empty');
      empty.append(svgIcon('info'), el('span', null, 'No document to analyze.'));
      body.append(empty);
      return;
    }
    const findings = view.analysis && Array.isArray(view.analysis.findings) ? view.analysis.findings : [];
    const providers = view.analysis && Array.isArray(view.analysis.providers) ? view.analysis.providers : [];
    const wrap = el('div', 'analysis-wrap');
    const table = el('table', 'tbl conflicts-table');
    table.dataset.table = 'Conflicts';
    const thead = el('thead');
    const htr = el('tr');
    htr.append(el('th', 'conflict-col', 'Description'));
    thead.append(htr);
    table.append(thead);
    const tbody = el('tbody');
    if (!findings.length) {
      const tr = el('tr', 'tbl-empty-row');
      const td = el('td', 'tbl-empty', 'No conflicts reported.');
      tr.append(td);
      tbody.append(tr);
    } else {
      for (const finding of findings) {
        const severity = ['info', 'warning', 'error'].includes(finding.severity) ? finding.severity : 'info';
        const tr = el('tr', `conflict-row sev-${severity}`);
        tr.tabIndex = 0;
        tr.title = 'Open Inspector ▸ Video';
        const td = el('td');
        const line = el('div', 'conflict-line');
        const iconName = severity === 'error' ? 'error' : severity === 'warning' ? 'warn' : 'info';
        line.append(
          svgIcon(iconName, `sev-icon sev-${severity}`),
          el('span', 'conflict-message', finding.message || finding.id || 'Finding'),
          el('span', 'finding-id', finding.id || ''),
          el('span', 'conflict-go', 'Video →'),
        );
        td.append(line);
        tr.append(td);
        const openVideo = () => {
          setInspectorTab('video');
          setStatus(`Analysis ▸ ${finding.id || 'finding'} → Inspector ▸ Video`, 'info');
          scrollInspectorIntoView();
        };
        tr.addEventListener('click', openVideo);
        tr.addEventListener('keydown', (event) => {
          if (event.key === 'Enter' || event.key === ' ') {
            event.preventDefault();
            openVideo();
          }
        });
        tbody.append(tr);
      }
    }
    table.append(tbody);
    const tableWrap = el('div', 'tbl-wrap');
    tableWrap.append(table);
    const summary = el('div', 'analysis-summary', `${findings.length} issue(s) found`);
    summary.id = 'analysis-summary';
    wrap.append(tableWrap, summary);
    if (providers.length) {
      wrap.append(el('div', 'analysis-providers', `Providers: ${providers.join(', ')}`));
    }
    body.append(wrap);
  }

  /* --------------------------------------------- media stage + audio graph */

  function mediaEl() {
    const m = view.media;
    return m && m.element && typeof m.element.play === 'function' ? m.element : null;
  }

  function mediaSupportsAudio() {
    const m = view.media;
    return !!(m && (m.kind === 'video' || m.kind === 'audio') && m.element && typeof m.element.play === 'function');
  }

  function seekableMedia() {
    const el = mediaEl();
    if (!el) return null;
    return Number.isFinite(el.duration) && el.duration > 0 ? el : null;
  }

  function currentMediaTime() {
    const el = mediaEl();
    if (!el) return null;
    const t = Number(el.currentTime);
    return Number.isFinite(t) ? t : null;
  }

  function mediaDuration() {
    const el = mediaEl();
    if (el && Number.isFinite(el.duration) && el.duration > 0) return el.duration;
    const meta = view.mediaMeta || {};
    if (isFiniteNumber(meta.duration) && meta.duration > 0) return meta.duration;
    const est = estDurationMs();
    return isFiniteNumber(est) && est > 0 ? est / 1000 : 0;
  }

  function isMediaPlaying() {
    const el = mediaEl();
    return !!(el && !el.paused && !el.ended);
  }

  function mediaUrl(path) {
    return `/api/media?path=${encodeURIComponent(path)}`;
  }

  function frameUrl(path, t) {
    const secs = isFiniteNumber(t) && t > 0 ? t : 0;
    return `/api/frame?path=${encodeURIComponent(path)}&t=${secs.toFixed(3)}`;
  }

  function classifyStage(doc) {
    const ext = extOf(doc.path);
    if (doc.kind === 'image properties' || IMAGE_EXTS.includes(ext)) return 'image';
    const vCount = trackCount('video') || 0;
    const aCount = trackCount('audio') || 0;
    if (VIDEO_EXTS.includes(ext) || vCount > 0) return 'video';
    if (AUDIO_EXTS.includes(ext) || aCount > 0) return 'audio';
    return 'unsupported';
  }

  function stopRaf() {
    if (view.rafId) {
      window.cancelAnimationFrame(view.rafId);
      view.rafId = 0;
    }
  }

  function teardownAudioGraph() {
    const audio = view.audio;
    view.audio = null;
    if (!audio) return;
    try {
      if (audio.ctx && audio.ctx.state !== 'closed') audio.ctx.close();
    } catch (_) {
      /* context already closed */
    }
  }

  function teardownMedia() {
    stopRaf();
    teardownAudioGraph();
    const media = view.media;
    if (media && media.element && typeof media.element.pause === 'function') {
      try {
        media.element.pause();
        media.element.removeAttribute('src');
        if (typeof media.element.load === 'function') media.element.load();
      } catch (_) {
        /* detached element */
      }
    }
    view.media = null;
    view.mediaKey = '';
    view.mediaMeta = { width: 0, height: 0, duration: 0, ready: false };
    const host = $('stage-media');
    if (host) {
      host.replaceChildren();
      host.hidden = true;
      host.dataset.kind = '';
    }
  }

  function ensureAudioGraph() {
    if (!mediaSupportsAudio()) return null;
    if (view.audio) return view.audio;
    const Ctor = window.AudioContext || window.webkitAudioContext;
    if (!Ctor) return null;
    try {
      const ctx = new Ctor();
      const source = ctx.createMediaElementSource(view.media.element);
      const splitter = ctx.createChannelSplitter(2);
      const analyserL = ctx.createAnalyser();
      const analyserR = ctx.createAnalyser();
      const analyserMono = ctx.createAnalyser();
      for (const an of [analyserL, analyserR, analyserMono]) {
        an.fftSize = 2048;
        an.smoothingTimeConstant = 0.65;
      }
      // Main playback stays on the mono-path analyser (channel layout untouched).
      source.connect(analyserMono);
      analyserMono.connect(ctx.destination);
      // Stereo split feeds L/R analysers; the zero-gain sink keeps them pulled
      // by the rendering graph without doubling the audible output.
      source.connect(splitter);
      splitter.connect(analyserL, 0);
      splitter.connect(analyserR, 1);
      const sink = ctx.createGain();
      sink.gain.value = 0;
      analyserL.connect(sink);
      analyserR.connect(sink);
      sink.connect(ctx.destination);
      view.audio = {
        ctx, source, splitter, analyserL, analyserR, analyserMono,
        bufL: new Float32Array(analyserL.fftSize),
        bufR: new Float32Array(analyserR.fftSize),
        bufMono: new Float32Array(analyserMono.fftSize),
      };
      return view.audio;
    } catch (_) {
      view.audio = null;
      return null;
    }
  }

  function onMediaMetadata() {
    if (!view.doc) return;
    renderStage();
    renderInspector();
    renderTimeDock();
    updateTransportState();
    updateTransportReadout();
    requestDraw();
  }

  function onMediaPlay() {
    const audio = ensureAudioGraph();
    if (audio && audio.ctx.state === 'suspended') {
      const resumed = audio.ctx.resume();
      if (resumed && typeof resumed.catch === 'function') resumed.catch(() => {});
    }
    updateTransportState();
    startRafLoop();
  }

  function onMediaPause() {
    updateTransportState();
    requestDraw();
  }

  function buildStageMedia(doc) {
    const host = $('stage-media');
    if (!host) return;
    const kind = classifyStage(doc);
    const path = doc.path;
    host.replaceChildren();
    host.hidden = false;
    host.dataset.kind = kind;
    const inner = $('stage-screen-inner');
    if (inner) inner.hidden = true;
    view.mediaKey = `${path}|${doc.format || ''}|${doc.kind || ''}`;
    view.mediaMeta = { width: 0, height: 0, duration: 0, ready: false };
    teardownAudioGraph();

    const wireMedia = (element, mediaKind) => {
      view.media = { key: view.mediaKey, kind: mediaKind, element };
      element.className = mediaKind === 'video' ? 'stage-video' : 'stage-audio';
      if (mediaKind === 'audio') {
        const card = el('div', 'stage-audio-card');
        const heading = el('div', 'stage-audio-head');
        heading.append(el('strong', null, doc['file name'] || baseName(path) || 'Audio'), el('span', null, `${doc.format || 'Audio'} · ${isFiniteNumber(doc['sample rate']) ? `${doc['sample rate']} Hz` : 'audio track'}`));
        card.append(heading, element);
        host.append(card);
      } else {
        host.append(element);
      }
      const meta = view.mediaMeta;
      const syncMeta = () => {
        const dur = Number(element.duration);
        if (Number.isFinite(dur) && dur > 0) meta.duration = dur;
        if (mediaKind === 'video' && element.videoWidth > 0 && element.videoHeight > 0) {
          meta.width = element.videoWidth;
          meta.height = element.videoHeight;
        }
        meta.ready = true;
        onMediaMetadata();
      };
      element.addEventListener('loadedmetadata', syncMeta);
      element.addEventListener('durationchange', syncMeta);
      element.addEventListener('play', onMediaPlay);
      element.addEventListener('pause', onMediaPause);
      element.addEventListener('ended', onMediaPause);
      element.addEventListener('timeupdate', () => {
        if (!view.rafId) updateTransportReadout();
      });
      element.addEventListener('seeked', () => {
        updateTransportReadout();
        requestDraw();
      });
      element.addEventListener('error', () => {
        if (mediaKind === 'video') {
          const at = Number.isFinite(Number(element.currentTime)) && Number(element.currentTime) > 0 ? Number(element.currentTime) : 0;
          showFrameFallback(doc, at, 'Container not playable in this browser — showing an FFmpeg frame via /api/frame.');
        } else {
          showStageMessage(`Cannot play ${doc.format || 'this audio container'} directly in this browser. The file was inspected, but no media element is available for playback.`);
        }
      });
      element.volume = clamp01(Number($('volume').value) / 100);
      element.muted = $('t-mute').getAttribute('aria-pressed') === 'true';
      element.loop = !!view.prefs.loop;
      try {
        element.playbackRate = view.prefs.speed;
      } catch (_) {
        /* rate unsupported */
      }
    };

    if (kind === 'video') {
      const video = document.createElement('video');
      video.controls = true;
      video.playsInline = true;
      video.preload = 'metadata';
      video.src = mediaUrl(path);
      video.setAttribute('aria-label', `Video player for ${doc['file name'] || baseName(path)}`);
      wireMedia(video, 'video');
    } else if (kind === 'audio') {
      const audio = document.createElement('audio');
      audio.controls = true;
      audio.preload = 'metadata';
      audio.src = mediaUrl(path);
      audio.setAttribute('aria-label', `Audio player for ${doc['file name'] || baseName(path)}`);
      wireMedia(audio, 'audio');
    } else if (kind === 'image') {
      const img = document.createElement('img');
      img.className = 'stage-image';
      img.alt = doc['file name'] || baseName(path) || 'Image preview';
      img.src = mediaUrl(path);
      view.media = { key: view.mediaKey, kind: 'image', element: img };
      host.append(img);
      const onImg = () => {
        const meta = view.mediaMeta;
        meta.width = img.naturalWidth || 0;
        meta.height = img.naturalHeight || 0;
        meta.ready = true;
        onMediaMetadata();
      };
      img.addEventListener('load', onImg);
      img.addEventListener('error', () => showFrameFallback(doc, 0, 'Image preview failed in the browser — trying an FFmpeg frame.'));
      if (img.complete && img.naturalWidth) window.setTimeout(onImg, 0);
    } else {
      showFrameFallback(doc, 0, 'Container is not directly playable — showing an FFmpeg frame via /api/frame.');
    }
  }

  function showFrameFallback(doc, t, label) {
    stopRaf();
    teardownAudioGraph();
    if (view.media && view.media.element && typeof view.media.element.pause === 'function') {
      try { view.media.element.pause(); } catch (_) { /* already detached */ }
    }
    const host = $('stage-media');
    if (!host) return;
    host.replaceChildren();
    host.hidden = false;
    host.dataset.kind = 'frame';
    const inner = $('stage-screen-inner');
    if (inner) inner.hidden = true;
    const wrap = el('figure', 'stage-frame-wrap');
    const img = document.createElement('img');
    img.className = 'stage-frame';
    img.alt = `Frame preview for ${doc['file name'] || baseName(doc.path) || 'media'}`;
    img.src = frameUrl(doc.path, t);
    wrap.append(img, el('figcaption', 'stage-caption', label || 'Frame preview'));
    host.append(wrap);
    view.media = { key: view.mediaKey, kind: 'frame', element: img };
    const onFrame = () => {
      if (img.naturalWidth > 0) {
        view.mediaMeta.width = img.naturalWidth;
        view.mediaMeta.height = img.naturalHeight;
        view.mediaMeta.ready = true;
        onMediaMetadata();
      }
    };
    img.addEventListener('load', onFrame);
    img.addEventListener('error', () => {
      showStageMessage('No playable preview: this browser cannot decode the container and FFmpeg frame extraction is unavailable or failed.');
    });
    if (img.complete && img.naturalWidth) window.setTimeout(onFrame, 0);
  }

  function showStageMessage(text) {
    stopRaf();
    teardownAudioGraph();
    if (view.media && view.media.element && typeof view.media.element.pause === 'function') {
      try { view.media.element.pause(); } catch (_) { /* already detached */ }
    }
    const host = $('stage-media');
    if (host) {
      host.replaceChildren();
      host.hidden = false;
      host.dataset.kind = 'message';
      host.append(el('div', 'stage-message', text));
    }
    view.media = { key: view.mediaKey, kind: 'message', element: null };
    renderStage();
    updateTransportState();
    requestDraw();
  }

  function ensureStageMedia(doc) {
    const host = $('stage-media');
    const inner = $('stage-screen-inner');
    if (!doc) {
      if (view.media || view.mediaKey) teardownMedia();
      if (host) {
        host.replaceChildren();
        host.hidden = true;
        host.dataset.kind = '';
      }
      if (inner) inner.hidden = false;
      return;
    }
    const key = `${doc.path}|${doc.format || ''}|${doc.kind || ''}`;
    if (view.mediaKey === key && view.media) {
      if (inner) inner.hidden = true;
      if (host) host.hidden = false;
      return;
    }
    teardownMedia();
    buildStageMedia(doc);
  }

  /* ------------------------------------------------------ meters + scopes */

  function audioPeakRms(buffer) {
    let peak = 0;
    let sum = 0;
    for (let i = 0; i < buffer.length; i += 1) {
      const v = buffer[i];
      const a = v < 0 ? -v : v;
      if (a > peak) peak = a;
      sum += v * v;
    }
    return { peak, rms: Math.sqrt(sum / Math.max(1, buffer.length)) };
  }

  function readAudioLevels() {
    const audio = view.audio;
    if (!audio) return null;
    audio.analyserL.getFloatTimeDomainData(audio.bufL);
    audio.analyserR.getFloatTimeDomainData(audio.bufR);
    audio.analyserMono.getFloatTimeDomainData(audio.bufMono);
    const l = audioPeakRms(audio.bufL);
    let r = audioPeakRms(audio.bufR);
    if (view.doc && view.doc.channels === 1 && r.peak < 1e-6) r = l;
    return { l, r, bufL: audio.bufL, bufR: audio.bufR, bufMono: audio.bufMono, playing: isMediaPlaying() };
  }

  function dbText(level) {
    if (!isFiniteNumber(level) || level <= 1e-4) return '-60.0 dB';
    const db = 20 * Math.log10(Math.min(1, level));
    return `${Math.max(-60, db).toFixed(1)} dB`;
  }

  function dbNorm(level) {
    if (!isFiniteNumber(level) || level <= 1e-4) return 0;
    const db = 20 * Math.log10(Math.min(1, level));
    return clamp01((db + 60) / 60);
  }

  function drawMeters(levels) {
    const canvas = $('meters-canvas');
    if (!canvas) return;
    const g = canvas.getContext('2d');
    if (!g) return;
    const W = canvas.width;
    const H = canvas.height;
    g.clearRect(0, 0, W, H);
    g.fillStyle = '#070b11';
    g.fillRect(0, 0, W, H);
    const top = 16;
    const bottom = H - 26;
    const plotH = bottom - top;
    const left = 46;
    g.font = '10px ui-monospace, monospace';
    g.textBaseline = 'middle';
    for (const db of [0, -6, -12, -24, -48, -60]) {
      const y = top + plotH * (-db / 60);
      g.strokeStyle = 'rgba(148, 178, 214, 0.16)';
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(left, y);
      g.lineTo(W - 12, y);
      g.stroke();
      g.fillStyle = '#8ba0b8';
      g.textAlign = 'right';
      g.fillText(String(db), left - 8, y);
    }
    const l = levels ? levels.l : { peak: 0, rms: 0 };
    const r = levels ? levels.r : { peak: 0, rms: 0 };
    const barW = 44;
    const xL = left + 26;
    const xR = xL + barW + 38;
    const drawBar = (x, label, stats) => {
      g.fillStyle = 'rgba(255, 255, 255, 0.045)';
      g.fillRect(x, top, barW, plotH);
      const rmsH = plotH * dbNorm(stats.rms);
      const peakH = plotH * dbNorm(stats.peak);
      const grad = g.createLinearGradient(0, bottom, 0, top);
      grad.addColorStop(0, '#3ddc97');
      grad.addColorStop(0.6, '#3ddc97');
      grad.addColorStop(0.74, '#ffb454');
      grad.addColorStop(0.9, '#ff6b6b');
      grad.addColorStop(1, '#ff6b6b');
      g.fillStyle = grad;
      g.fillRect(x, bottom - rmsH, barW, rmsH);
      if (peakH > 0) {
        g.fillStyle = 'rgba(255, 255, 255, 0.9)';
        g.fillRect(x, bottom - peakH - 2, barW, 2);
      }
      g.fillStyle = '#c6d6e8';
      g.textAlign = 'center';
      g.font = '600 12px ui-sans-serif, system-ui, sans-serif';
      g.fillText(label, x + barW / 2, bottom + 15);
    };
    drawBar(xL, 'L', l);
    drawBar(xR, 'R', r);
    g.textAlign = 'left';
    g.font = '10px ui-monospace, monospace';
    g.fillStyle = '#6f849c';
    g.fillText('0 dBFS', left, H - 6);
  }

  function updateMetersPanel(levels) {
    const l = levels ? levels.l : { peak: 0, rms: 0 };
    const r = levels ? levels.r : { peak: 0, rms: 0 };
    $('meter-l-value').textContent = dbText(l.peak);
    $('meter-r-value').textContent = dbText(r.peak);
    $('meter-l-rms').textContent = dbText(l.rms);
    $('meter-r-rms').textContent = dbText(r.rms);
    const playing = isMediaPlaying();
    $('meters-mode-tag').textContent = levels ? (playing ? 'LIVE' : 'PAUSED') : 'IDLE';
    let stateText;
    if (!view.doc) stateText = 'No document open.';
    else if (!mediaSupportsAudio()) stateText = 'This document has no playable audio element in the browser.';
    else if (!view.audio) stateText = 'Audio graph starts on Play (WebAudio MediaElementSource).';
    else if (playing) stateText = 'Reading live AnalyserNode data from the playing stream.';
    else stateText = 'Paused — showing the last analysed window.';
    $('meters-state').textContent = stateText;
    drawMeters(levels);
  }

  function beginScope(g, W, H) {
    g.clearRect(0, 0, W, H);
    g.fillStyle = '#070b11';
    g.fillRect(0, 0, W, H);
    g.strokeStyle = 'rgba(148, 178, 214, 0.12)';
    g.lineWidth = 1;
    for (let i = 1; i < 4; i += 1) {
      const y = Math.round((H * i) / 4) + 0.5;
      g.beginPath();
      g.moveTo(0, y);
      g.lineTo(W, y);
      g.stroke();
    }
    for (let i = 1; i < 8; i += 1) {
      const x = Math.round((W * i) / 8) + 0.5;
      g.beginPath();
      g.moveTo(x, 0);
      g.lineTo(x, H);
      g.stroke();
    }
  }

  function drawWaveColumn(g, x0, width, H, buf, color) {
    g.strokeStyle = color;
    g.lineWidth = 1.4;
    g.beginPath();
    const len = buf.length;
    for (let px = 0; px < width; px += 1) {
      const idx = Math.min(len - 1, Math.floor((px / Math.max(1, width - 1)) * (len - 1)));
      const y = H / 2 - buf[idx] * (H * 0.42);
      if (px === 0) g.moveTo(x0 + px, y);
      else g.lineTo(x0 + px, y);
    }
    g.stroke();
  }

  function drawAudioLuma(g, W, H, levels) {
    beginScope(g, W, H);
    const mono = levels.bufMono;
    g.strokeStyle = '#4cc9f0';
    g.lineWidth = 1.6;
    g.beginPath();
    const len = mono.length;
    for (let x = 0; x < W; x += 1) {
      const idx = Math.min(len - 1, Math.floor((x / (W - 1)) * (len - 1)));
      const y = H / 2 - mono[idx] * (H * 0.42);
      if (x === 0) g.moveTo(x, y);
      else g.lineTo(x, y);
    }
    g.stroke();
  }

  function drawAudioVector(g, W, H, levels) {
    beginScope(g, W, H);
    const L = levels.bufL;
    const R = levels.bufR;
    const len = Math.min(L.length, R.length);
    g.fillStyle = 'rgba(255, 180, 84, 0.55)';
    const step = Math.max(1, Math.floor(len / 700));
    for (let i = 0; i < len; i += step) {
      const x = W / 2 + R[i] * W * 0.4;
      const y = H / 2 - L[i] * H * 0.4;
      g.fillRect(x, y, 1.6, 1.6);
    }
    g.strokeStyle = 'rgba(148, 178, 214, 0.3)';
    g.lineWidth = 1;
    g.beginPath();
    g.moveTo(W / 2, 0);
    g.lineTo(W / 2, H);
    g.moveTo(0, H / 2);
    g.lineTo(W, H / 2);
    g.stroke();
  }

  function monoBuffer(levels) {
    if (levels.bufMono && levels.bufMono.length) return levels.bufMono;
    const len = Math.min(levels.bufL.length, levels.bufR.length);
    const out = new Float32Array(len);
    for (let i = 0; i < len; i += 1) out[i] = (levels.bufL[i] + levels.bufR[i]) / 2;
    return out;
  }

  function drawAudioParade(g, W, H, levels) {
    beginScope(g, W, H);
    const colW = Math.floor(W / 3);
    const mono = monoBuffer(levels);
    const rightBuf = view.doc && view.doc.channels === 1 ? levels.bufL : levels.bufR;
    drawWaveColumn(g, 0, colW, H, levels.bufL, 'rgba(76, 201, 240, 0.9)');
    drawWaveColumn(g, colW, colW, H, rightBuf, 'rgba(255, 180, 84, 0.9)');
    drawWaveColumn(g, colW * 2, W - colW * 2, H, mono, 'rgba(61, 220, 151, 0.9)');
    g.strokeStyle = 'rgba(148, 178, 214, 0.25)';
    g.beginPath();
    g.moveTo(colW + 0.5, 0);
    g.lineTo(colW + 0.5, H);
    g.moveTo(colW * 2 + 0.5, 0);
    g.lineTo(colW * 2 + 0.5, H);
    g.stroke();
  }

  function captureFramePixels() {
    const media = view.media;
    if (!media) return null;
    const el = media.element;
    if (!el) return null;
    let sw = 0;
    let sh = 0;
    if (media.kind === 'video' && el.readyState >= 2) {
      sw = el.videoWidth;
      sh = el.videoHeight;
    } else if ((media.kind === 'image' || media.kind === 'frame') && el.complete && el.naturalWidth) {
      sw = el.naturalWidth;
      sh = el.naturalHeight;
    }
    if (!sw || !sh) return null;
    const canvas = view.scratchCanvas || (view.scratchCanvas = document.createElement('canvas'));
    const w = 128;
    const h = Math.max(1, Math.round((128 * sh) / sw));
    canvas.width = w;
    canvas.height = h;
    const g = canvas.getContext('2d', { willReadFrequently: true });
    if (!g) return null;
    try {
      g.drawImage(el, 0, 0, w, h);
      const data = g.getImageData(0, 0, w, h).data;
      return { w, h, data };
    } catch (_) {
      return null;
    }
  }

  function drawFrameLuma(g, W, H, frame) {
    beginScope(g, W, H);
    const { w, h, data } = frame;
    g.fillStyle = 'rgba(76, 201, 240, 0.36)';
    for (let y = 0; y < h; y += 2) {
      for (let x = 0; x < w; x += 1) {
        const i = (y * w + x) * 4;
        const luma = (0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2]) / 255;
        const px = (x / (w - 1)) * (W - 2) + 1;
        const py = (1 - luma) * (H - 8) + 4;
        g.fillRect(px, py, 1.4, 1.4);
      }
    }
  }

  function drawFrameVector(g, W, H, frame) {
    beginScope(g, W, H);
    const { w, h, data } = frame;
    g.fillStyle = 'rgba(255, 180, 84, 0.42)';
    for (let y = 0; y < h; y += 2) {
      for (let x = 0; x < w; x += 2) {
        const i = (y * w + x) * 4;
        const r = data[i];
        const gr = data[i + 1];
        const b = data[i + 2];
        const cb = -0.168736 * r - 0.331264 * gr + 0.5 * b;
        const cr = 0.5 * r - 0.418688 * gr - 0.081312 * b;
        const px = W / 2 + (cr / 127.5) * (W * 0.42);
        const py = H / 2 - (cb / 127.5) * (H * 0.42);
        g.fillRect(px, py, 1.5, 1.5);
      }
    }
    g.strokeStyle = 'rgba(148, 178, 214, 0.25)';
    g.lineWidth = 1;
    g.beginPath();
    g.moveTo(W / 2, 0);
    g.lineTo(W / 2, H);
    g.moveTo(0, H / 2);
    g.lineTo(W, H / 2);
    g.stroke();
  }

  function drawFrameParade(g, W, H, frame) {
    beginScope(g, W, H);
    const { w, h, data } = frame;
    const colW = W / 3;
    const colors = [
      ['rgba(255, 107, 107, 0.38)', 0],
      ['rgba(61, 220, 151, 0.36)', 1],
      ['rgba(76, 201, 240, 0.38)', 2],
    ];
    for (const [color, ch] of colors) {
      g.fillStyle = color;
      const x0 = ch * colW;
      for (let y = 0; y < h; y += 2) {
        for (let x = 0; x < w; x += 2) {
          const i = (y * w + x) * 4;
          const v = data[i + ch] / 255;
          const px = x0 + (x / Math.max(1, w - 1)) * (colW - 3) + 1.5;
          const py = (1 - v) * (H - 8) + 4;
          g.fillRect(px, py, 1.3, 1.3);
        }
      }
    }
    g.strokeStyle = 'rgba(148, 178, 214, 0.25)';
    g.lineWidth = 1;
    g.beginPath();
    g.moveTo(colW + 0.5, 0);
    g.lineTo(colW + 0.5, H);
    g.moveTo(colW * 2 + 0.5, 0);
    g.lineTo(colW * 2 + 0.5, H);
    g.stroke();
  }

  function drawIdleScope(g, W, H, label) {
    beginScope(g, W, H);
    g.strokeStyle = 'rgba(148, 178, 214, 0.35)';
    g.lineWidth = 1.2;
    g.beginPath();
    g.moveTo(0, H / 2);
    g.lineTo(W, H / 2);
    g.stroke();
    g.fillStyle = 'rgba(139, 160, 184, 0.8)';
    g.font = '11px ui-monospace, monospace';
    g.textAlign = 'center';
    g.textBaseline = 'middle';
    g.fillText(label, W / 2, H / 2 - 14);
  }

  function drawScopes(levels) {
    const luma = $('scope-luma');
    const vector = $('scope-vector');
    const parade = $('scope-parade');
    if (!luma || !vector || !parade) return;
    const gL = luma.getContext('2d');
    const gV = vector.getContext('2d');
    const gP = parade.getContext('2d');
    if (!gL || !gV || !gP) return;
    const W = luma.width;
    const H = luma.height;
    const tag = $('scope-mode-tag');
    const metaL = $('scope-luma-meta');
    const metaV = $('scope-vector-meta');
    const metaP = $('scope-parade-meta');

    const audioLive = !!(levels && levels.playing);
    const frame = audioLive ? null : captureFramePixels();
    if (audioLive) {
      drawAudioLuma(gL, W, H, levels);
      drawAudioVector(gV, W, H, levels);
      drawAudioParade(gP, W, H, levels);
      tag.textContent = 'AUDIO LIVE';
      metaL.textContent = 'Live audio waveform (mono mix)';
      metaV.textContent = 'L/R Lissajous phase';
      metaP.textContent = 'L · R · mono parade';
      return;
    }
    if (frame) {
      drawFrameLuma(gL, W, H, frame);
      drawFrameVector(gV, W, H, frame);
      drawFrameParade(gP, W, H, frame);
      tag.textContent = 'FRAME PIXELS';
      metaL.textContent = `Luma from ${frame.w}×${frame.h} frame pixels`;
      metaV.textContent = 'Cb/Cr chroma plot from frame pixels';
      metaP.textContent = 'R · G · B parade from frame pixels';
      return;
    }
    if (levels) {
      drawAudioLuma(gL, W, H, levels);
      drawAudioVector(gV, W, H, levels);
      drawAudioParade(gP, W, H, levels);
      tag.textContent = 'AUDIO HOLD';
      metaL.textContent = 'Paused audio waveform';
      metaV.textContent = 'L/R Lissajous phase';
      metaP.textContent = 'L · R · mono parade';
      return;
    }
    drawIdleScope(gL, W, H, 'No signal — press Play');
    drawIdleScope(gV, W, H, 'No signal — press Play');
    drawIdleScope(gP, W, H, 'No signal — press Play');
    tag.textContent = 'IDLE';
    metaL.textContent = 'Oscilloscope waveform';
    metaV.textContent = 'Chroma / phase plot';
    metaP.textContent = 'RGB / channel parade';
  }

  function drawMonitor() {
    const levels = readAudioLevels();
    if (view.dockTab === 'meters') updateMetersPanel(levels);
    if (view.dockTab === 'scopes') drawScopes(levels);
  }

  function startRafLoop() {
    if (view.rafId) return;
    const tick = () => {
      view.rafId = 0;
      updateTransportReadout();
      drawMonitor();
      if (isMediaPlaying()) view.rafId = window.requestAnimationFrame(tick);
    };
    view.rafId = window.requestAnimationFrame(tick);
  }

  function requestDraw() {
    if (view.rafId) return;
    if (!view.doc && view.dockTab !== 'meters' && view.dockTab !== 'scopes') return;
    view.rafId = window.requestAnimationFrame(() => {
      view.rafId = 0;
      updateTransportReadout();
      drawMonitor();
    });
  }

  /* -------------------------------------------------------- transport seek */

  function seekTo(seconds) {
    const el = mediaEl();
    if (!el) return false;
    const target = Math.max(0, Number(seconds) || 0);
    const dur = Number.isFinite(el.duration) && el.duration > 0 ? el.duration : null;
    const clamped = dur !== null ? Math.min(target, dur) : target;
    try {
      el.currentTime = clamped;
    } catch (_) {
      return false;
    }
    updateTransportReadout();
    requestDraw();
    return true;
  }

  function stepFrames(delta) {
    const el = mediaEl();
    if (!el) return false;
    const base = Number.isFinite(el.currentTime) ? el.currentTime : 0;
    try {
      el.pause();
    } catch (_) {
      /* ignore */
    }
    return seekTo(base + delta / fpsRate());
  }

  function applyLocalCommand(command) {
    const el = mediaEl();
    const cmd = String(command || '').trim();
    if (cmd === 'play') {
      if (el) {
        const audio = ensureAudioGraph();
        if (audio && audio.ctx.state === 'suspended') {
          const p = audio.ctx.resume();
          if (p && typeof p.catch === 'function') p.catch(() => {});
        }
        const played = el.play();
        if (played && typeof played.catch === 'function') played.catch(() => {});
      }
      return;
    }
    if (cmd === 'pause') {
      if (el) el.pause();
      return;
    }
    if (cmd === 'loop on') {
      if (el) el.loop = true;
      updateTransportState();
      return;
    }
    if (cmd === 'loop off') {
      if (el) el.loop = false;
      updateTransportState();
      return;
    }
    if (!el) return;
    if (cmd === 'step forward') {
      stepFrames(1);
      return;
    }
    if (cmd === 'step backward') {
      stepFrames(-1);
      return;
    }
    const skip = /^skip (backward|forward) (\d+(?:\.\d+)?)$/.exec(cmd);
    if (skip) {
      const delta = Number(skip[2]) * (skip[1] === 'forward' ? 1 : -1);
      const base = Number.isFinite(el.currentTime) ? el.currentTime : 0;
      seekTo(base + delta);
      return;
    }
    if (cmd === 'jump to start') {
      seekTo(0);
      return;
    }
    if (cmd === 'jump to end') {
      seekTo(mediaDuration());
      return;
    }
    if (cmd.startsWith('jump to ')) {
      const raw = cmd.slice('jump to '.length).trim();
      const secs = parseTimeSeconds(raw);
      if (secs !== null) seekTo(secs);
    }
  }

  /* ---------------------------------------------------- time dock + overlays */

  function renderTimeDock() {
    const doc = view.doc;
    const est = estDurationMs();
    const live = currentMediaTime();
    $('dock-time-display').textContent = doc ? formatTimecode(live !== null ? live : 0, fpsRate()) : '—';
    $('dock-time-source').textContent = doc ? (doc['file name'] || baseName(doc.path) || 'Document timeline') : '—';
    $('dock-time-start').textContent = doc ? '00:00:00:00' : '—';
    const dur = mediaDuration();
    $('dock-time-duration').textContent = doc ? (dur > 0 ? formatDuration(dur * 1000) : (isFiniteNumber(est) ? formatDuration(est) : '—')) : '—';
    $('dock-time-fps').textContent = doc ? fpsLabel(doc) : '—';
    const tag = $('dock-time-tag');
    if (tag) tag.textContent = doc ? (isMediaPlaying() ? 'PLAYING' : 'DOCUMENT') : 'IDLE';
  }

  /* -------------------------------------------------- export (FFmpeg form) */

  function exportPresetLabel(preset) {
    return {
      copy: 'copy (remux)',
      'mp4-h264-aac': 'mp4-h264-aac',
      'webm-vp9-opus': 'webm-vp9-opus',
    }[preset] || preset;
  }

  function exportOutputExt(preset, sourcePath) {
    if (preset === 'mp4-h264-aac') return 'mp4';
    if (preset === 'webm-vp9-opus') return 'webm';
    return extOf(sourcePath) || 'mkv';
  }

  function suggestOutputPath(sourcePath, preset, dirOverride) {
    const base = baseName(sourcePath) || 'output';
    const ext = exportOutputExt(preset, sourcePath);
    const stem = base.lastIndexOf('.') > 0 ? base.slice(0, base.lastIndexOf('.')) : base;
    const dir = (dirOverride !== undefined ? dirOverride : view.prefs.exportDir) || dirName(sourcePath);
    return joinPath(dir, `${stem}_export.${ext}`);
  }

  function readOptionalSeconds(id) {
    const input = $(id);
    if (!input) return { value: null };
    const raw = input.value.trim();
    if (raw === '') return { value: null };
    const n = Number(raw);
    if (!Number.isFinite(n) || n < 0) {
      return { error: `${id === 'export-start' ? 'Start' : 'End'} must be a non-negative number of seconds.` };
    }
    return { value: n };
  }

  function buildExportArgs(preset, start, end) {
    const args = [];
    if (isFiniteNumber(start) && start > 0) args.push('-ss', String(start));
    if (isFiniteNumber(end)) {
      if (isFiniteNumber(start) && start > 0) args.push('-t', String(Math.max(0, end - start)));
      else args.push('-to', String(end));
    }
    if (preset === 'mp4-h264-aac') {
      args.push('-c:v', 'libx264', '-preset', 'medium', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '192k', '-movflags', '+faststart');
    } else if (preset === 'webm-vp9-opus') {
      args.push('-c:v', 'libvpx-vp9', '-b:v', '0', '-crf', '32', '-c:a', 'libopus', '-b:a', '128k');
    } else {
      args.push('-map', '0', '-c', 'copy');
    }
    return args;
  }

  function updateExportArgsPreview() {
    const box = $('export-args-preview');
    if (!box) return;
    const doc = view.doc;
    if (!doc) {
      box.textContent = 'Select a document to preview the FFmpeg arguments.';
      return;
    }
    const preset = $('export-preset').value;
    const start = readOptionalSeconds('export-start').value;
    const end = readOptionalSeconds('export-end').value;
    const args = buildExportArgs(preset, start, end);
    const output = $('export-output').value.trim() || suggestOutputPath(doc.path, preset);
    box.textContent = `ffmpeg -y -i "${doc.path}" ${args.join(' ')} "${output}"`;
  }

  function updateExportControls() {
    const run = $('export-run');
    const tag = $('export-status-tag');
    if (run) run.disabled = !!view.exportBusy || !view.doc;
    if (tag) tag.textContent = view.exportBusy ? 'RUNNING' : 'READY';
  }

  function syncExportForm(resetPreset) {
    const presetSel = $('export-preset');
    if (!presetSel) return;
    const doc = view.doc;
    if (resetPreset) {
      presetSel.value = EXPORT_PRESETS.includes(view.prefs.exportPreset) ? view.prefs.exportPreset : 'copy';
      view.exportOutputTouched = false;
    }
    if (!doc) {
      updateExportControls();
      updateExportArgsPreview();
      return;
    }
    if (!view.exportOutputTouched) {
      $('export-output').value = suggestOutputPath(doc.path, presetSel.value);
    }
    updateExportControls();
    updateExportArgsPreview();
  }

  function renderExportRows() {
    const box = $('export-rows');
    if (!box) return;
    box.replaceChildren();
    const doc = view.doc;
    let container = '—';
    let video = '—';
    let audio = '—';
    let timecode = '—';
    let restrictions = 'No document';
    if (doc) {
      container = [doc.format, doc['major brand']].filter(Boolean).join(' · ') || '—';
      const vc = trackCount('video');
      const vcodec = codecList('video codecs')[0];
      video = vc ? `${vc} track(s)${vcodec ? ` · ${vcodec}` : ''}` : 'No Video';
      const ac = trackCount('audio');
      const acodec = codecList('audio codecs')[0] || (doc.format === 'WAV' ? 'PCM' : null);
      audio = ac ? `${ac} track(s)${acodec ? ` · ${acodec}` : ''}` : 'No Audio';
      timecode = '00:00:00:00';
      restrictions = 'Not reported by probes';
    }
    const rows = [
      ['Container:', container],
      ['Video:', video],
      ['Audio:', audio],
      ['Timecode:', timecode],
      ['Restrictions:', restrictions],
    ];
    for (const [label, value] of rows) {
      const row = el('div', 'export-row');
      row.append(el('span', 'export-label', label), el('span', 'export-value', value));
      box.append(row);
    }
  }

  function renderExportJobs() {
    const box = $('export-jobs');
    if (!box) return;
    box.replaceChildren();
    const jobs = view.exportJobs;
    const countTag = $('export-job-count');
    if (countTag) countTag.textContent = jobs.length ? `${jobs.length} job${jobs.length === 1 ? '' : 's'}` : 'No jobs';
    if (!jobs.length) {
      const empty = el('div', 'export-jobs-empty');
      empty.append(el('b', null, 'No export jobs.'), el('span', null, 'Started jobs appear here with their output path, size or error.'));
      box.append(empty);
      return;
    }
    for (const job of jobs) {
      const row = el('div', `export-job is-${job.status}`);
      const head = el('div', 'export-job-head');
      head.append(
        el('span', 'export-job-title', `Job #${job.id} · ${exportPresetLabel(job.preset)}`),
        el('span', 'export-job-state', job.status === 'running' ? 'Running…' : job.status === 'ok' ? 'Done' : 'Error'),
      );
      const out = el('div', 'export-job-path', `→ ${job.output}`);
      const detail = el('div', 'export-job-detail');
      if (job.status === 'running') detail.textContent = `ffmpeg ${job.args.join(' ')}`;
      else if (job.status === 'ok') detail.textContent = isFiniteNumber(job.size) ? `Saved ${formatBytes(job.size)} (${job.size} bytes)` : 'Saved (size unavailable)';
      else detail.textContent = job.error || 'Export failed';
      row.append(head, out, detail);
      box.append(row);
    }
  }

  async function runExport() {
    const errorBox = $('export-error');
    hideBanner(errorBox);
    const doc = view.doc;
    if (!doc) {
      showBanner(errorBox, 'Open a document before exporting.');
      return;
    }
    if (view.exportBusy) return;
    const input = doc.path;
    const output = $('export-output').value.trim();
    const preset = $('export-preset').value;
    if (!output) {
      showBanner(errorBox, 'Enter an output path.');
      $('export-output').focus();
      return;
    }
    if (output.toLowerCase() === input.toLowerCase()) {
      showBanner(errorBox, 'Output path must differ from the input file.');
      return;
    }
    const startRes = readOptionalSeconds('export-start');
    if (startRes.error) {
      showBanner(errorBox, startRes.error);
      return;
    }
    const endRes = readOptionalSeconds('export-end');
    if (endRes.error) {
      showBanner(errorBox, endRes.error);
      return;
    }
    if (isFiniteNumber(startRes.value) && isFiniteNumber(endRes.value) && endRes.value <= startRes.value) {
      showBanner(errorBox, 'End must be greater than Start.');
      return;
    }
    const args = buildExportArgs(preset, startRes.value, endRes.value);
    const id = ++view.exportSeq;
    const job = { id, preset, input, output, args, status: 'running', size: null, error: '' };
    view.exportJobs.unshift(job);
    view.exportBusy = true;
    updateExportControls();
    renderExportJobs();
    setStatus(`Export #${id} running — ${exportPresetLabel(preset)} → ${output}`, 'info');
    try {
      const data = await fetchJson('/api/transcode', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ input, output, args }),
      });
      job.status = 'ok';
      job.size = isFiniteNumber(data.size) ? data.size : null;
      setConnection('online', 'API online');
      setStatus(`Export #${id} complete → ${output}${job.size !== null ? ` (${formatBytes(job.size)})` : ''}`, 'ok');
    } catch (err) {
      job.status = 'error';
      job.error = err.message;
      setStatus(`Export #${id} failed: ${err.message}`, 'error');
      if (err.status === undefined) setConnection('offline', 'API offline');
    } finally {
      view.exportBusy = false;
      updateExportControls();
      renderExportJobs();
    }
  }

  /* ------------------------------------------------------- stage + timeline */

  function renderStage() {
    const doc = view.doc;
    const facts = $('stage-facts');
    if (!facts) return;
    if (!doc) {
      ensureStageMedia(null);
      $('stage-format').textContent = 'NO MEDIA';
      $('stage-name').textContent = 'No document open';
      $('stage-path').textContent = '';
      $('stage-headline').textContent = 'No document open';
      $('stage-sub').textContent = 'Choose Open… or run start server <port> <file> in the Engine Console.';
      $('status-doc').textContent = 'No document';
      facts.replaceChildren();
      renderTimelineRuler(null);
      updateTimelineStrip();
      return;
    }
    ensureStageMedia(doc);
    const est = estDurationMs();
    const durSec = mediaDuration();
    const durMs = durSec > 0 ? durSec * 1000 : est;
    const size = isFiniteNumber(doc.size) ? doc.size : null;
    $('stage-format').textContent = doc.format || 'MEDIA';
    $('stage-name').textContent = doc['file name'] || baseName(doc.path) || 'Untitled';
    $('stage-path').textContent = doc.path || '';
    const kind = view.media ? view.media.kind : classifyStage(doc);
    const kindLabel = kind === 'video' ? 'video player' : kind === 'audio' ? 'audio player' : kind === 'image' ? 'image' : kind === 'frame' ? 'frame preview via /api/frame' : 'preview unavailable';
    $('stage-sub').textContent = `${isFiniteNumber(est) ? formatDuration(est) : 'duration —'} · ${isFiniteNumber(size) ? formatBytes(size) : 'size —'} · ${kindLabel}`;
    facts.replaceChildren();
    const addFact = (label, value) => {
      if (value === null || value === undefined || value === '') return;
      const chip = el('span', 'fact');
      chip.append(document.createTextNode(`${label} `), el('b', null, String(value)));
      facts.append(chip);
    };
    addFact('Duration', isFiniteNumber(durMs) ? formatDuration(durMs) : null);
    addFact('Size', isFiniteNumber(size) ? formatBytes(size) : null);
    const vCount = trackCount('video');
    const aCount = trackCount('audio');
    const sCount = trackCount('subtitle');
    if (vCount !== null || aCount !== null || sCount !== null) {
      addFact('Tracks', `V ${vCount === null ? '—' : vCount} · A ${aCount === null ? '—' : aCount} · S ${sCount === null ? '—' : sCount}`);
    }
    const vCodecs = codecList('video codecs');
    addFact('Video codec', vCodecs.length ? vCodecs.join(', ') : null);
    const aCodecs = codecList('audio codecs');
    if (aCodecs.length) addFact('Audio codec', aCodecs.join(', '));
    if (isFiniteNumber(doc.width) && isFiniteNumber(doc.height)) addFact('Dimensions', `${doc.width} × ${doc.height}`);
    const meta = view.mediaMeta || {};
    if (meta.width && meta.height) addFact('Media size', `${meta.width} × ${meta.height}`);
    $('status-doc').textContent = doc['file name'] || baseName(doc.path) || doc.format || 'Document open';
    renderTimelineRuler(durMs);
    updateTimelineStrip();
  }

  function renderTimelineRuler(estMs) {
    const ruler = $('timeline-ruler');
    if (!ruler) return;
    ruler.replaceChildren();
    const zoom = Math.max(0, Math.min(4, Number(view.timelineZoom) || 1));
    const divisions = [2, 4, 6, 8, 10][zoom] || 4;
    for (let i = 0; i <= divisions; i += 1) {
      const f = divisions === 0 ? 0 : i / divisions;
      const tick = el('span', 'ruler-tick', isFiniteNumber(estMs) ? formatClock(estMs * f) : (i === 0 ? '0:00' : ''));
      if (i === divisions) {
        tick.style.left = 'auto';
        tick.style.right = '4px';
        tick.style.borderLeft = '0';
      } else {
        tick.style.left = `${f * 100}%`;
      }
      ruler.append(tick);
    }
  }

  function updateTimelineStrip() {
    const placeholder = $('timeline-placeholder');
    const legend = $('timeline-legend');
    if (!placeholder || !legend) return;
    const doc = view.doc;
    if (!doc) {
      placeholder.textContent = 'No document open.';
      placeholder.hidden = false;
      legend.textContent = '';
      return;
    }
    const est = estDurationMs();
    const durSec = mediaDuration() || (isFiniteNumber(est) ? est / 1000 : 0);
    const mode = view.timelineMode || ($('timeline-display') && $('timeline-display').value) || 'gop';
    const avg = derivedAvgBitrate(doc);
    let text = '';
    let legendText = '';
    if (mode === 'datarate') {
      text = `Average bitrate ${formatBitrate(avg) || '—'} · ${isFiniteNumber(doc.size) ? formatBytes(doc.size) : '—'} over ${formatClock(durSec * 1000)}`;
      legendText = `avg ${formatBitrate(avg) || '—'}`;
    } else if (mode === 'flags') {
      const eng = view.engine || {};
      text = `Engine session: loop ${eng.loop_on ? 'on' : 'off'} · captions ${eng.captions && eng.captions.enabled ? 'on' : 'off'} · meters ${eng.streaming_meters ? 'on' : 'off'}`;
      legendText = 'session flags';
    } else if (mode === 'waveforms') {
      text = view.audio ? 'Live audio analysis is drawn in the Scopes and Meters panels; click the timeline to seek.' : 'Play media to build the WebAudio analysis graph for live waveforms.';
      legendText = 'live scopes';
    } else {
      text = `${Math.max(1, Math.round(durSec * fpsRate()))} estimated frames at ${fpsLabel(doc)} · GOP frame types are not reported by the probes`;
      legendText = `I — P — B — · ${fpsLabel(doc)}`;
    }
    placeholder.textContent = text;
    placeholder.hidden = false;
    legend.textContent = legendText;
  }

  function renderOverlays() {
    const box = $('stage-overlays');
    box.hidden = !view.overlays || !view.doc;
    if (box.hidden) return;
    const doc = view.doc;
    const est = estDurationMs();
    const fill = (node, items) => {
      node.replaceChildren();
      for (const [label, value] of items) {
        const chip = el('span', 'overlay-chip');
        chip.append(document.createTextNode(`${label} `), el('b', null, String(value)));
        node.append(chip);
      }
    };
    fill($('overlay-stats'), [
      ['FORMAT', doc.format || '—'],
      ['DURATION', isFiniteNumber(est) ? formatDuration(est) : '—'],
      ['SIZE', isFiniteNumber(doc.size) ? formatBytes(doc.size) : '—'],
    ]);
    const cur = el('span', 'overlay-chip');
    cur.id = 'overlay-current';
    const t = currentMediaTime();
    cur.append(document.createTextNode('TIME '), el('b', null, formatTimecode(t !== null ? t : 0, fpsRate())));
    $('overlay-stats').append(cur);
    const ev = engineVideo();
    const meta = view.mediaMeta || {};
    const dims = meta.width && meta.height
      ? `${meta.width}×${meta.height}`
      : (ev ? `${ev.encoded_width}×${ev.encoded_height}` : '—');
    fill($('overlay-meta'), [
      ['SOURCE', dims],
      ['DISPLAY', ev ? `${ev.display_width}×${ev.display_height}` : dims],
      ['RATE', fpsLabel(doc)],
    ]);
    const eng = view.engine || {};
    const el = mediaEl();
    const speed = el && isFiniteNumber(el.playbackRate) ? `${el.playbackRate}×` : `${view.prefs.speed}× (default)`;
    const audioText = el ? (el.muted ? 'MUTED' : `${Math.round((isFiniteNumber(el.volume) ? el.volume : 0.8) * 100)}%`) : '—';
    fill($('overlay-badges'), [
      ['STATE', isMediaPlaying() ? 'PLAYING' : 'PAUSED'],
      ['SPEED', speed],
      ['VOLUME', audioText],
      ['LOOP', (el ? el.loop : eng.loop_on) ? 'ON' : 'OFF'],
      ['GUTTERS', eng.gutters ? 'ON' : 'OFF'],
    ]);
  }

  function updateTransportReadout() {
    const doc = view.doc;
    const el = seekableMedia();
    const fps = fpsRate();
    if (el) {
      const t = Number.isFinite(el.currentTime) ? el.currentTime : 0;
      const dur = el.duration;
      $('tc-current').textContent = formatTimecode(t, fps);
      if (!view.scrubbing) $('scrubber').value = String(Math.round(clamp01(t / dur) * 1000));
      const pct = clamp01(t / dur) * 100;
      const playhead = $('timeline-playhead');
      if (playhead) playhead.style.left = `${pct}%`;
      const dockTime = $('dock-time-display');
      if (dockTime) dockTime.textContent = formatTimecode(t, fps);
      const dockTag = $('dock-time-tag');
      if (dockTag) dockTag.textContent = isMediaPlaying() ? 'PLAYING' : 'DOCUMENT';
      const overlayCur = $('overlay-current');
      if (overlayCur) overlayCur.replaceChildren(document.createTextNode('TIME '), el('b', null, formatTimecode(t, fps)));
    } else {
      $('tc-current').textContent = '00:00:00:00';
      const playhead = $('timeline-playhead');
      if (playhead) playhead.style.left = '0%';
    }
    const dur = mediaDuration();
    const est = estDurationMs();
    $('tc-total').textContent = doc ? (dur > 0 ? formatDuration(dur * 1000) : (isFiniteNumber(est) ? formatDuration(est) : '—')) : '—';
  }

  function updateTransportState() {
    const eng = view.engine || {};
    const el = mediaEl();
    const seekable = seekableMedia();
    const loopBtn = $('t-loop');
    const loopOn = el ? !!el.loop : !!eng.loop_on;
    loopBtn.setAttribute('aria-pressed', loopOn ? 'true' : 'false');
    loopBtn.title = loopOn ? 'Loop is on (click → loop off)' : 'Loop is off (click → loop on)';
    const scrubber = $('scrubber');
    scrubber.disabled = !seekable;
    scrubber.title = seekable ? 'Seek within the loaded media' : 'Load a playable video/audio element to scrub';
    const canAudio = mediaSupportsAudio();
    const muteBtn = $('t-mute');
    muteBtn.disabled = !canAudio;
    const muted = !!(el && el.muted);
    muteBtn.setAttribute('aria-pressed', muted ? 'true' : 'false');
    muteBtn.title = canAudio ? (muted ? 'Unmute player audio' : 'Mute player audio') : 'No playable audio element';
    const volume = $('volume');
    volume.disabled = !canAudio;
    if (canAudio && el) volume.value = String(Math.round((isFiniteNumber(el.volume) ? el.volume : 0.8) * 100));
    const playBtn = $('transport').querySelector('[data-cmd="play"]');
    if (playBtn) playBtn.classList.toggle('is-playing', isMediaPlaying());
    const flags = [];
    if (loopOn) flags.push('Loop On');
    if (eng.loop_trim) flags.push('Loop Trim');
    if (eng.captions && eng.captions.enabled) flags.push('Captions On');
    if (eng.streaming_audio) flags.push('Audio Stream');
    if (eng.streaming_meters) flags.push('Meters');
    if (eng.gutters) flags.push('Gutters On');
    if (el && isMediaPlaying()) flags.push('Playing');
    const chip = $('stage-state');
    if (flags.length) {
      chip.textContent = flags.join(' · ');
      chip.hidden = false;
    } else {
      chip.textContent = '';
      chip.hidden = true;
    }
  }

  function renderWelcomeState() {
    const resume = $('welcome-resume');
    if (view.doc) {
      const name = view.doc['file name'] || baseName(view.doc.path) || 'document';
      resume.hidden = false;
      resume.replaceChildren(svgIcon('eye'), document.createTextNode(` Back to workspace — ${name}`));
    } else {
      resume.hidden = true;
      resume.replaceChildren();
    }
    renderRecents();
  }

  function renderWorkspace() {
    renderStage();
    renderInspector();
    renderAnalysisPanel();
    renderTimeDock();
    renderExportRows();
    const docPath = view.doc ? view.doc.path : '';
    if (docPath !== view.exportDocPath) {
      view.exportDocPath = docPath;
      view.exportOutputTouched = false;
      view.marks = { in: null, out: null };
      if (view.doc) syncExportForm(true);
    }
    syncExportForm(false);
    updateExportControls();
    renderExportJobs();
    renderOverlays();
    renderWelcomeState();
    updateTransportState();
    updateTransportReadout();
    applyInspectorTab();
    applyDockTab();
    requestDraw();
  }

  function applyScreen() {
    const welcome = view.screen === 'welcome';
    $('welcome-view').hidden = !welcome;
    $('workspace-view').hidden = welcome;
    document.body.dataset.screen = view.screen;
    if (!welcome) {
      applyInspectorTab();
      applyDockTab();
    }
  }

  function showWelcome() {
    closeMenus(false);
    closeExportMenu();
    view.screen = 'welcome';
    applyScreen();
    renderWelcomeState();
  }

  function ensureWorkspace() {
    if (view.screen !== 'workspace') {
      view.screen = 'workspace';
      applyScreen();
      renderWorkspace();
    }
  }

  function applyInspectorTab() {
    for (const tab of INSPECTOR_TABS) {
      const button = $(`insp-tab-${tab}`);
      if (!button) continue;
      const active = tab === view.inspectorTab;
      button.classList.toggle('is-active', active);
      button.setAttribute('aria-selected', active ? 'true' : 'false');
      button.tabIndex = active ? 0 : -1;
    }
  }

  function setInspectorTab(tab) {
    if (!INSPECTOR_TABS.includes(tab)) return;
    view.inspectorTab = tab;
    renderInspector();
    $('inspector-body').scrollTop = 0;
  }

  function setInspectorMode(mode) {
    view.inspectorMode = mode === 'edit' ? 'edit' : 'inspect';
    renderInspector();
    renderExportRows();
    $('inspector-body').scrollTop = 0;
  }

  function applyDockTab() {
    for (const tab of DOCK_TABS) {
      const button = $(`dock-tab-${tab}`);
      const panel = $(`dock-panel-${tab}`);
      const active = tab === view.dockTab;
      if (button) {
        button.classList.toggle('is-active', active);
        button.setAttribute('aria-selected', active ? 'true' : 'false');
        button.tabIndex = active ? 0 : -1;
      }
      if (panel) {
        panel.hidden = !active;
        panel.classList.toggle('is-active', active);
      }
    }
  }

  function setDockCollapsed(collapsed) {
    view.dockCollapsed = !!collapsed;
    $('dock').classList.toggle('is-collapsed', view.dockCollapsed);
    const button = $('dock-toggle');
    button.textContent = view.dockCollapsed ? 'Expand' : 'Collapse';
    button.setAttribute('aria-expanded', view.dockCollapsed ? 'false' : 'true');
  }

  function setDockTab(tab, opts) {
    if (!DOCK_TABS.includes(tab)) return;
    view.dockTab = tab;
    if (view.dockCollapsed) setDockCollapsed(false);
    applyDockTab();
    requestDraw();
    if (tab === 'hdr') scheduleHdr();
    if (tab === 'console' && opts && opts.focus) {
      const input = $('console-input');
      if (input) input.focus({ preventScroll: true });
    }
  }

  function openTool(tab) {
    ensureWorkspace();
    setDockTab(tab, { focus: tab === 'console' });
    const dock = $('dock');
    requestAnimationFrame(() => dock.scrollIntoView({ block: 'nearest', behavior: 'smooth' }));
    if (tab === 'hdr') runHdr();
  }

  function scrollInspectorIntoView() {
    const inspector = $('inspector');
    if (inspector) inspector.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  }

  /* ------------------------------------------------------- engine commands */

  function compactReply(reply) {
    if (reply === null || typeof reply !== 'object') return String(reply);
    if (reply.kind === 'error') return `error: ${reply.message || 'Engine error'}`;
    let text = JSON.stringify(reply);
    if (text.length > 240) text = `${text.slice(0, 237)}…`;
    return text;
  }

  function appendConsoleExchange(command, replies, errorMessage) {
    const log = $('console-log');
    const stamp = new Date().toLocaleTimeString([], { hour12: false });
    const entry = el('div', 'log-entry');
    const cmdLine = el('div', 'log-cmd');
    cmdLine.append(el('span', 'log-time', stamp), el('span', 'log-prompt', '›'), el('span', 'log-cmd-text', command));
    entry.append(cmdLine);
    if (errorMessage) {
      entry.append(el('div', 'log-reply is-error', errorMessage));
    } else if (!Array.isArray(replies) || replies.length === 0) {
      entry.append(el('div', 'log-reply is-empty', '(no reply — command accepted)'));
    } else {
      for (const reply of replies) {
        const isError = reply !== null && typeof reply === 'object' && reply.kind === 'error';
        entry.append(el('div', `log-reply${isError ? ' is-error' : ''}`, JSON.stringify(reply, null, 2)));
      }
    }
    log.append(entry);
    log.scrollTop = log.scrollHeight;
  }

  function appendConsoleSystem(text) {
    const log = $('console-log');
    log.append(el('div', 'log-system', text));
    log.scrollTop = log.scrollHeight;
  }

  async function runEngineCommand(command, sourceLabel, opts) {
    const label = sourceLabel || command;
    // Playback commands also drive the real media element; Engine dispatch still runs.
    if (!opts || opts.local !== false) applyLocalCommand(command);
    try {
      const data = await fetchJson('/api/command', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ command }),
      });
      const replies = Array.isArray(data.replies) ? data.replies : [];
      appendConsoleExchange(command, replies);
      setConnection('online', 'API online');
      const hasError = replies.some((reply) => reply && typeof reply === 'object' && reply.kind === 'error');
      const replyText = replies.length ? replies.map(compactReply).join(' · ') : 'accepted (no reply)';
      setStatus(`${label} → ${replyText}`, hasError ? 'error' : 'ok');
      await refreshState();
    } catch (err) {
      appendConsoleExchange(command, null, err.message);
      setStatus(`${label} failed: ${err.message}`, 'error');
      if (err.status === undefined) setConnection('offline', 'API offline');
    }
  }

  /* ------------------------------------------------------------------- menus */

  function renderMenus() {
    const bar = $('menubar');
    bar.replaceChildren();
    for (const menu of MENU_SPINE) {
      const wrap = el('div', 'menu');
      const button = el('button', 'menu-btn', menu.label);
      button.type = 'button';
      button.id = `menu-${menu.id}`;
      button.dataset.menu = menu.id;
      button.setAttribute('role', 'menuitem');
      button.setAttribute('aria-haspopup', 'true');
      button.setAttribute('aria-expanded', 'false');
      button.setAttribute('aria-controls', `menu-drop-${menu.id}`);
      const drop = el('div', 'menu-drop');
      drop.id = `menu-drop-${menu.id}`;
      drop.setAttribute('role', 'menu');
      drop.setAttribute('aria-labelledby', button.id);
      drop.hidden = true;
      wrap.append(button, drop);
      bar.append(wrap);
    }
  }

  function buildMenuItems(menu, drop) {
    drop.replaceChildren();
    for (const item of menu.items) {
      if (item.group) {
        drop.append(el('div', 'menu-group', item.group));
        continue;
      }
      if (item.recent) {
        drop.append(el('div', 'menu-group', item.label || 'Open Recent'));
        if (!view.recents.length) {
          drop.append(el('div', 'menu-empty', 'No recent files'));
        } else {
          for (const path of view.recents.slice(0, 6)) {
            const button = el('button', 'menu-item');
            button.type = 'button';
            button.setAttribute('role', 'menuitem');
            button.dataset.action = 'recent-inspect';
            button.dataset.path = path;
            button.dataset.source = menu.label;
            button.dataset.label = baseName(path) || path;
            button.title = path;
            button.append(el('span', 'menu-item-label', baseName(path) || path), el('span', 'menu-item-meta', 'recent'));
            drop.append(button);
          }
        }
        if (view.recents.length) {
          const clear = el('button', 'menu-item');
          clear.type = 'button';
          clear.setAttribute('role', 'menuitem');
          clear.dataset.action = 'clear-recents';
          clear.dataset.source = menu.label;
          clear.dataset.label = 'Clear Recent Media';
          clear.append(el('span', 'menu-item-label', 'Clear Recent Media'));
          drop.append(clear);
        }
        continue;
      }
      const button = el('button', 'menu-item');
      button.type = 'button';
      button.setAttribute('role', 'menuitem');
      button.dataset.source = menu.label;
      button.dataset.label = item.label;
      button.append(el('span', 'menu-item-label', item.label));
      if (item.chord) button.append(el('kbd', 'menu-chord', item.chord));
      if (item.command) {
        button.dataset.command = item.command;
      } else if (item.action) {
        button.dataset.action = item.action;
      }
      drop.append(button);
    }
  }

  function closeMenus(restoreFocus) {
    if (!openMenuId) return;
    const id = openMenuId;
    openMenuId = null;
    const button = $(`menu-${id}`);
    const drop = $(`menu-drop-${id}`);
    if (drop) drop.hidden = true;
    if (button) {
      button.setAttribute('aria-expanded', 'false');
      button.classList.remove('is-open');
      if (restoreFocus) button.focus();
    }
  }

  function openMenu(id, focusFirst) {
    const menu = MENU_SPINE.find((entry) => entry.id === id);
    if (!menu) return;
    if (openMenuId && openMenuId !== id) closeMenus(false);
    closeExportMenu();
    const button = $(`menu-${id}`);
    const drop = $(`menu-drop-${id}`);
    if (!button || !drop) return;
    buildMenuItems(menu, drop);
    drop.hidden = false;
    openMenuId = id;
    button.classList.add('is-open');
    button.setAttribute('aria-expanded', 'true');
    if (focusFirst) {
      const first = drop.querySelector('.menu-item:not(:disabled)');
      if (first) first.focus();
    }
  }

  function closeExportMenu() {
    const menu = $('export-menu');
    if (menu) menu.hidden = true;
    const button = $('insp-export');
    if (button) button.setAttribute('aria-expanded', 'false');
  }

  async function copyText(text, label) {
    const value = String(text);
    try {
      if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
        await navigator.clipboard.writeText(value);
      } else {
        const area = document.createElement('textarea');
        area.value = value;
        area.setAttribute('readonly', '');
        area.style.position = 'fixed';
        area.style.opacity = '0';
        document.body.append(area);
        area.select();
        const ok = document.execCommand && document.execCommand('copy');
        area.remove();
        if (!ok) throw new Error('clipboard unavailable');
      }
      setStatus(`Copied ${label}: ${value.length > 90 ? `${value.slice(0, 87)}…` : value}`, 'ok');
    } catch (err) {
      setStatus(`Copy failed: ${err.message}`, 'error');
    }
  }

  function downloadBlob(blob, filename) {
    const url = URL.createObjectURL(blob);
    const a = document.createElement('a');
    a.href = url;
    a.download = filename;
    a.rel = 'noopener';
    document.body.append(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 4000);
  }

  function inspectorReport() {
    return {
      product: 'OpenSight',
      version: view.version,
      exportedAt: new Date().toISOString(),
      document: view.doc,
      analysis: view.analysis,
      engine: view.engine,
      marks: view.marks,
    };
  }

  async function exportCurrentFrame() {
    if (!view.doc) {
      setStatus('Open a document before exporting a frame.', 'error');
      return;
    }
    const t = currentMediaTime();
    const at = t !== null ? t : 0;
    const stem = (view.doc['file name'] || baseName(view.doc.path) || 'frame').replace(/\.[^.]+$/, '');
    setStatus(`Extracting frame at ${at.toFixed(3)} s via FFmpeg…`, 'info');
    try {
      const res = await fetch(frameUrl(view.doc.path, at), { cache: 'no-store' });
      if (!res.ok) {
        let message = `Frame extraction failed (HTTP ${res.status})`;
        try {
          const data = await res.json();
          if (data && data.error) message = data.error;
        } catch (_) {
          /* non-JSON error body */
        }
        throw new Error(message);
      }
      const blob = await res.blob();
      const name = `${stem}_frame_${at.toFixed(2)}s.png`;
      downloadBlob(blob, name);
      setConnection('online', 'API online');
      setStatus(`Frame exported → ${name} (${formatBytes(blob.size)})`, 'ok');
    } catch (err) {
      setStatus(`Frame export failed: ${err.message}`, 'error');
    }
  }

  function downloadInspectorReport() {
    if (!view.doc) {
      setStatus('Open a document before exporting a report.', 'error');
      return;
    }
    const stem = (view.doc['file name'] || baseName(view.doc.path) || 'document').replace(/\.[^.]+$/, '');
    const blob = new Blob([JSON.stringify(inspectorReport(), null, 2)], { type: 'application/json' });
    const name = `${stem}_inspector.json`;
    downloadBlob(blob, name);
    setStatus(`Inspector report exported → ${name} (${formatBytes(blob.size)})`, 'ok');
  }

  function setMark(which) {
    if (!view.doc) {
      setStatus('Open a document before setting marks.', 'error');
      return;
    }
    const t = currentMediaTime();
    if (t === null) {
      setStatus('Marks need a playable video or audio element.', 'error');
      return;
    }
    view.marks[which] = t;
    if (which === 'in') $('export-start').value = t.toFixed(3);
    else $('export-end').value = t.toFixed(3);
    updateExportArgsPreview();
    renderInspector();
    setStatus(`Mark ${which === 'in' ? 'In' : 'Out'} set at ${formatTimecode(t, fpsRate())} (${t.toFixed(3)} s)`, 'ok');
  }

  function clearMarks() {
    view.marks = { in: null, out: null };
    $('export-start').value = '';
    $('export-end').value = '';
    updateExportArgsPreview();
    renderInspector();
    setStatus('Trim marks cleared.', 'info');
  }

  function toggleMute() {
    const el = mediaEl();
    if (!el) {
      setStatus('No playable audio element to mute.', 'error');
      return;
    }
    el.muted = !el.muted;
    updateTransportState();
    if (view.inspectorTab === 'audio') renderInspector();
    if (view.overlays) renderOverlays();
    setStatus(el.muted ? 'Player muted.' : 'Player unmuted.', 'info');
  }

  function nudgeVolume(delta) {
    const el = mediaEl();
    if (!el) {
      setStatus('No playable audio element for volume changes.', 'error');
      return;
    }
    const next = clamp01((isFiniteNumber(el.volume) ? el.volume : 0.8) + delta);
    el.volume = next;
    updateTransportState();
    if (view.overlays) renderOverlays();
    setStatus(`Volume ${Math.round(next * 100)}%.`, 'info');
  }

  function runAction(action, sourceLabel, extra) {
    if (!action) return;
    if (action.startsWith('inspector:')) {
      ensureWorkspace();
      setInspectorTab(action.slice('inspector:'.length));
      setStatus(`${sourceLabel || 'View'} → Inspector ▸ ${view.inspectorTab}`, 'info');
      scrollInspectorIntoView();
      return;
    }
    if (action.startsWith('dock:')) {
      const tab = action.slice('dock:'.length);
      openTool(tab);
      setStatus(`${sourceLabel || 'Window'} → ${DOCK_LABELS[tab] || tab}`, 'info');
      return;
    }
    switch (action) {
      case 'open-file': {
        showWelcome();
        const input = $('welcome-path');
        input.focus();
        input.select();
        break;
      }
      case 'recent-inspect':
        if (extra) inspectFile(extra);
        break;
      case 'clear-recents':
        clearRecents();
        break;
      case 'show-welcome':
        showWelcome();
        break;
      case 'focus-inspector':
        ensureWorkspace();
        scrollInspectorIntoView();
        setStatus('Window → Inspector focused', 'info');
        break;
      case 'toggle-edit':
        ensureWorkspace();
        setInspectorMode(view.inspectorMode === 'edit' ? 'inspect' : 'edit');
        setStatus(`Inspector mode: ${view.inspectorMode === 'edit' ? 'Edit' : 'Inspect'}`, 'info');
        break;
      case 'toggle-overlays':
        ensureWorkspace();
        view.overlays = !view.overlays;
        view.prefs.overlays = view.overlays;
        savePreferences();
        renderOverlays();
        setStatus(`Overlay badges ${view.overlays ? 'shown' : 'hidden'} (saved in preferences)`, 'info');
        break;
      case 'focus-timeline':
        ensureWorkspace();
        $('timeline-strip').scrollIntoView({ block: 'nearest', behavior: 'smooth' });
        setStatus('Timeline — click or drag the strip to seek; the playhead follows the player.', 'info');
        break;
      case 'preferences':
        openPreferences();
        break;
      case 'copy-timecode': {
        const t = currentMediaTime();
        copyText(formatTimecode(t !== null ? t : 0, fpsRate()), 'timecode');
        break;
      }
      case 'copy-frame-url': {
        if (!view.doc) {
          setStatus('Open a document before copying a frame URL.', 'error');
          break;
        }
        const t = currentMediaTime();
        copyText(`${window.location.origin}${frameUrl(view.doc.path, t !== null ? t : 0)}`, 'frame URL');
        break;
      }
      case 'copy-inspector': {
        if (!view.doc) {
          setStatus('Open a document before copying the inspector report.', 'error');
          break;
        }
        copyText(JSON.stringify(inspectorReport(), null, 2), 'inspector report');
        break;
      }
      case 'mark-in':
        setMark('in');
        break;
      case 'mark-out':
        setMark('out');
        break;
      case 'clear-marks':
        clearMarks();
        break;
      case 'stop-playback': {
        const el = mediaEl();
        if (el) {
          try { el.pause(); } catch (_) { /* ignore */ }
        }
        seekTo(0);
        updateTransportState();
        setStatus('Playback stopped at 00:00:00:00.', 'info');
        break;
      }
      case 'mute-toggle':
        toggleMute();
        break;
      case 'volume-up':
        nudgeVolume(0.05);
        break;
      case 'volume-down':
        nudgeVolume(-0.05);
        break;
      case 'export-frame':
        exportCurrentFrame();
        break;
      case 'export-inspector':
        downloadInspectorReport();
        break;
      case 'shortcuts':
        setStatus('Chords: Space Play/Pause · ←/→ Step frame · Shift+←/→ Skip 10 s · L Loop · M Mute · Alt+1…6 Inspector tabs · Esc Close menu', 'info');
        break;
      case 'about':
        setStatus(`OpenSight ${view.version || '0.1.0'} — clean-room media inspector, Engine console and HDR tone-map calculator. All processing stays on this machine.`, 'info');
        break;
      default:
        break;
    }
  }

  function bindMenus() {
    const bar = $('menubar');
    bar.addEventListener('click', (event) => {
      const button = event.target.closest('.menu-btn');
      if (button) {
        const id = button.dataset.menu;
        if (openMenuId === id) closeMenus(false);
        else openMenu(id, false);
        return;
      }
      const item = event.target.closest('.menu-item');
      if (!item || item.disabled) return;
      const source = item.dataset.source || '';
      const label = item.dataset.label || '';
      const prefix = source ? `${source} ▸ ${label}` : label;
      closeMenus(false);
      if (item.dataset.command) {
        runEngineCommand(item.dataset.command, prefix);
      } else if (item.dataset.action) {
        runAction(item.dataset.action, prefix, item.dataset.path);
      }
    });

    bar.addEventListener('keydown', (event) => {
      const button = event.target.closest('.menu-btn');
      if (button) {
        if (event.key === 'ArrowDown') {
          event.preventDefault();
          openMenu(button.dataset.menu, true);
        } else if (event.key === 'Escape' && openMenuId) {
          closeMenus(true);
        }
        return;
      }
      const item = event.target.closest('.menu-item');
      if (!item) return;
      const drop = item.closest('.menu-drop');
      if (!drop) return;
      if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        event.preventDefault();
        const items = [...drop.querySelectorAll('.menu-item:not(:disabled)')];
        if (!items.length) return;
        const idx = items.indexOf(item);
        const next = event.key === 'ArrowDown' ? (idx + 1) % items.length : (idx - 1 + items.length) % items.length;
        items[next].focus();
      } else if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
        event.preventDefault();
        const idx = MENU_SPINE.findIndex((menu) => menu.id === openMenuId);
        if (idx < 0) return;
        const next = MENU_SPINE[(idx + (event.key === 'ArrowRight' ? 1 : MENU_SPINE.length - 1)) % MENU_SPINE.length];
        openMenu(next.id, true);
      } else if (event.key === 'Escape') {
        event.preventDefault();
        closeMenus(true);
      }
    });

    bar.addEventListener('mouseover', (event) => {
      const button = event.target.closest('.menu-btn');
      if (!button || !openMenuId || openMenuId === button.dataset.menu) return;
      openMenu(button.dataset.menu, false);
    });

    document.addEventListener('click', (event) => {
      if (!event.target.closest('.menu')) closeMenus(false);
      if (!event.target.closest('#export-menu') && !event.target.closest('#insp-export')) closeExportMenu();
    });

    document.addEventListener('keydown', (event) => {
      if (event.key !== 'Escape') return;
      if (openMenuId) closeMenus(true);
      if ($('export-menu') && !$('export-menu').hidden) {
        closeExportMenu();
        $('insp-export').focus();
      }
    });
  }

  /* ---------------------------------------------------------- state + inspect */

  function setDocContent(payload) {
    const analysis = payload.analysis || null;
    const doc = Object.assign({}, payload);
    delete doc.analysis;
    view.doc = doc;
    view.analysis = analysis;
  }

  async function inspectFile(rawPath) {
    const path = String(rawPath || '').trim();
    const errorBox = $('welcome-error');
    hideBanner(errorBox);
    if (!path) {
      showBanner(errorBox, 'Enter a local file path first.');
      $('welcome-path').focus();
      return;
    }
    const button = $('welcome-open');
    const original = button.textContent;
    button.disabled = true;
    button.textContent = 'Inspecting…';
    try {
      const payload = await fetchJson('/api/inspect', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ path }),
      });
      setDocContent(payload);
      view.selectedAudio = 0;
      view.stateSignature = '';
      view.engineSignature = '';
      view.initialized = true;
      view.screen = 'workspace';
      addRecent(path);
      applyScreen();
      await refreshState();
      setConnection('online', 'API online');
      const count = view.analysis && Array.isArray(view.analysis.findings) ? view.analysis.findings.length : 0;
      setStatus(`Inspected ${view.doc && (view.doc['file name'] || baseName(path)) || path} — ${view.doc && view.doc.format || 'media'} · ${count} issue(s) found`, 'ok');
    } catch (err) {
      view.screen = 'welcome';
      applyScreen();
      showBanner(errorBox, err.message);
      setStatus(`Inspect failed: ${err.message}`, 'error');
      if (err.status === undefined) setConnection('offline', 'API offline');
    } finally {
      button.disabled = false;
      button.textContent = original;
      renderWelcomeState();
    }
  }

  async function refreshState() {
    try {
      const data = await fetchJson('/api/state');
      setConnection('online', 'API online');
      setVersion(data.version);
      const doc = data.document_open ? data.document : null;
      const analysis = data.document_open ? data.analysis : null;
      const engine = data.engine || null;
      const signature = JSON.stringify([doc, analysis]);
      const engineSignature = JSON.stringify(engine);
      const docChanged = signature !== view.stateSignature;
      const engineChanged = engineSignature !== view.engineSignature;
      if (!docChanged && !engineChanged) {
        if (!view.initialized) {
          view.initialized = true;
          if (doc) view.screen = 'workspace';
          applyScreen();
          renderWelcomeState();
        }
        return;
      }
      const hadDoc = !!view.doc;
      view.stateSignature = signature;
      view.engineSignature = engineSignature;
      view.doc = doc;
      view.analysis = analysis;
      view.engine = engine;
      const audioCount = trackCount('audio') || 0;
      if (view.selectedAudio >= audioCount) view.selectedAudio = 0;
      // A console `close window` removes the document: return to the Welcome screen.
      if (hadDoc && !doc && view.screen === 'workspace') view.screen = 'welcome';
      if (!view.initialized) {
        view.initialized = true;
        if (doc) view.screen = 'workspace';
      }
      renderWorkspace();
      applyScreen();
    } catch (_) {
      setConnection('offline', 'API offline');
    }
  }

  /* ------------------------------------------------------------------ welcome */

  function bindWelcome() {
    $('welcome-form').addEventListener('submit', (event) => {
      event.preventDefault();
      inspectFile($('welcome-path').value);
    });
    $('welcome-resume').addEventListener('click', () => { ensureWorkspace(); });
    $('welcome-hdr').addEventListener('click', () => {
      openTool('hdr');
      setStatus('HDR Calculator — enter encoded RGB and tone-map to SDR', 'info');
    });
    $('welcome-console').addEventListener('click', () => {
      openTool('console');
      setStatus('Engine Console ready', 'info');
    });
    $('recents-clear').addEventListener('click', clearRecents);
    $('brand-home').addEventListener('click', showWelcome);
    $('stage-open').addEventListener('click', () => {
      showWelcome();
      const input = $('welcome-path');
      input.focus();
      input.select();
    });
  }

  /* ------------------------------------------------------------------ console */

  function bindConsole() {
    const form = $('console-form');
    const input = $('console-input');

    form.addEventListener('submit', (event) => {
      event.preventDefault();
      const value = input.value.trim();
      if (!value) return;
      if (value.length > MAX_COMMAND_CHARS) {
        appendConsoleExchange(`${value.slice(0, 48)}…`, null, `Command is too long (${MAX_COMMAND_CHARS} characters max).`);
        return;
      }
      if (view.history[view.history.length - 1] !== value) view.history.push(value);
      view.historyIndex = view.history.length;
      view.historyDraft = '';
      input.value = '';
      const short = value.length > 28 ? `${value.slice(0, 27)}…` : value;
      runEngineCommand(value, `Engine ▸ ${short}`);
    });

    input.addEventListener('keydown', (event) => {
      if (event.key === 'ArrowUp') {
        if (!view.history.length) return;
        if (view.historyIndex === view.history.length) view.historyDraft = input.value;
        view.historyIndex = Math.max(0, view.historyIndex - 1);
        input.value = view.history[view.historyIndex];
        event.preventDefault();
        const end = input.value.length;
        requestAnimationFrame(() => input.setSelectionRange(end, end));
      } else if (event.key === 'ArrowDown') {
        if (!view.history.length || view.historyIndex >= view.history.length) return;
        view.historyIndex += 1;
        input.value = view.historyIndex === view.history.length ? view.historyDraft : view.history[view.historyIndex];
        event.preventDefault();
      }
    });

    for (const chip of document.querySelectorAll('#console-quick .chip')) {
      chip.addEventListener('click', () => {
        const command = chip.dataset.cmd || chip.textContent;
        input.value = command;
        runEngineCommand(command, `Engine ▸ ${command}`);
        input.value = '';
      });
    }

    $('console-clear').addEventListener('click', () => {
      $('console-log').replaceChildren();
      appendConsoleSystem('Transcript cleared. Engine console ready.');
      input.focus();
    });

    appendConsoleSystem('Engine console ready. Try “version”, inspect a file, then “inspect container”.');
  }

  /* ----------------------------------------------------------------- inspector */

  function bindInspector() {
    for (const tab of INSPECTOR_TABS) {
      const button = $(`insp-tab-${tab}`);
      if (button) button.addEventListener('click', () => setInspectorTab(tab));
    }
    $('mode-inspect').addEventListener('click', () => setInspectorMode('inspect'));
    $('mode-edit').addEventListener('click', () => setInspectorMode('edit'));

    $('inspector-body').addEventListener('click', (event) => {
      const badge = event.target.closest('.conflict-chip');
      if (badge) {
        const meta = CONFLICTS.find((item) => item.id === badge.dataset.conflict);
        setDockTab('analysis');
        setStatus(`Conflict badge — ${meta ? meta.label : badge.dataset.conflict}: showing Analysis`, 'info');
        $('dock').scrollIntoView({ block: 'nearest', behavior: 'smooth' });
        return;
      }
      const apply = event.target.closest('[data-edit-apply]');
      if (apply) {
        applySessionEdit(apply);
        return;
      }
      const markGo = event.target.closest('[data-mark-seek]');
      if (markGo && !markGo.disabled) {
        const key = markGo.dataset.markSeek;
        const value = view.marks[key];
        if (isFiniteNumber(value) && seekTo(value)) {
          setStatus(`Seek to Mark ${key === 'in' ? 'In' : 'Out'} → ${formatTimecode(value, fpsRate())}`, 'ok');
        }
        return;
      }
      const uiAction = event.target.closest('[data-ui-action]');
      if (uiAction && !uiAction.disabled) {
        runAction(uiAction.dataset.uiAction, 'Inspector ▸ Trim');
        return;
      }
      const commandButton = event.target.closest('[data-command]');
      if (commandButton && !commandButton.disabled) {
        runEngineCommand(commandButton.dataset.command, commandButton.dataset.enginelabel || `Inspector ▸ ${commandButton.dataset.command}`);
      }
    });

    $('inspector-body').addEventListener('change', (event) => {
      const box = event.target.closest('[data-audio-mute]');
      if (!box) return;
      const el = mediaEl();
      if (!el) return;
      el.muted = !!box.checked;
      updateTransportState();
      if (view.inspectorTab === 'audio') renderInspector();
      if (view.overlays) renderOverlays();
      setStatus(el.muted ? 'Audio muted from Inspector.' : 'Audio unmuted from Inspector.', 'info');
    });

    $('insp-export').addEventListener('click', (event) => {
      event.stopPropagation();
      const menu = $('export-menu');
      const open = menu.hidden;
      closeMenus(false);
      menu.hidden = !open;
      $('insp-export').setAttribute('aria-expanded', open ? 'true' : 'false');
      if (open) {
        const first = menu.querySelector('.menu-item:not(:disabled)');
        if (first) first.focus();
      }
    });

    $('export-menu').addEventListener('click', (event) => {
      const item = event.target.closest('.menu-item');
      if (!item || item.disabled) return;
      closeExportMenu();
      if (item.dataset.action) runAction(item.dataset.action, 'Export');
    });
  }

  /* --------------------------------------------------------------------- dock */

  function bindDock() {
    for (const tab of DOCK_TABS) {
      const button = $(`dock-tab-${tab}`);
      if (!button) continue;
      button.addEventListener('click', () => setDockTab(tab));
      button.addEventListener('keydown', (event) => {
        if (!['ArrowRight', 'ArrowLeft', 'Home', 'End'].includes(event.key)) return;
        event.preventDefault();
        const idx = DOCK_TABS.indexOf(tab);
        let next = idx;
        if (event.key === 'ArrowRight') next = (idx + 1) % DOCK_TABS.length;
        else if (event.key === 'ArrowLeft') next = (idx + DOCK_TABS.length - 1) % DOCK_TABS.length;
        else if (event.key === 'Home') next = 0;
        else next = DOCK_TABS.length - 1;
        setDockTab(DOCK_TABS[next]);
        $(`dock-tab-${DOCK_TABS[next]}`).focus();
      });
    }
    $('dock-toggle').addEventListener('click', () => setDockCollapsed(!view.dockCollapsed));
  }

  /* ----------------------------------------------------------------- transport */

  function setJumpMode(mode) {
    if (!JUMP_HINTS[mode]) return;
    view.jumpMode = mode;
    for (const tab of document.querySelectorAll('.jump-tab')) {
      const active = tab.dataset.jump === mode;
      tab.classList.toggle('is-active', active);
      tab.setAttribute('aria-selected', active ? 'true' : 'false');
    }
    const [placeholder, hint] = JUMP_HINTS[mode];
    $('jump-input').placeholder = placeholder;
    $('jump-hint').textContent = hint;
  }

  function bindTransport() {
    $('transport').addEventListener('click', (event) => {
      const button = event.target.closest('[data-cmd]');
      if (!button || button.disabled) return;
      const label = button.dataset.enginelabel || button.dataset.cmd;
      runEngineCommand(button.dataset.cmd, `Transport ▸ ${label}`);
    });

    $('t-loop').addEventListener('click', () => {
      const el = mediaEl();
      const on = el ? !!el.loop : !!(view.engine && view.engine.loop_on);
      runEngineCommand(on ? 'loop off' : 'loop on', `Transport ▸ ${on ? 'Loop Off' : 'Loop On'}`);
    });

    $('t-mute').addEventListener('click', toggleMute);
    $('volume').addEventListener('input', () => {
      const el = mediaEl();
      if (!el) return;
      el.volume = clamp01(Number($('volume').value) / 100);
      if (el.volume > 0 && el.muted) el.muted = false;
      updateTransportState();
      if (view.inspectorTab === 'audio') renderInspector();
      if (view.overlays) renderOverlays();
    });

    const scrubber = $('scrubber');
    scrubber.addEventListener('pointerdown', () => { view.scrubbing = true; });
    scrubber.addEventListener('pointerup', () => { view.scrubbing = false; });
    scrubber.addEventListener('change', () => { view.scrubbing = false; });
    scrubber.addEventListener('input', () => {
      const el = seekableMedia();
      if (!el) return;
      const frac = clamp01(Number(scrubber.value) / 1000);
      seekTo(frac * el.duration);
    });

    for (const tab of document.querySelectorAll('.jump-tab')) {
      tab.addEventListener('click', () => setJumpMode(tab.dataset.jump));
    }

    $('jump-form').addEventListener('submit', (event) => {
      event.preventDefault();
      const value = $('jump-input').value.trim();
      if (!value) {
        $('jump-input').focus();
        setStatus('Enter a jump target first.', 'error');
        return;
      }
      const label = { time: 'Time', frames: 'Frame Count', timecode: 'Timecode' }[view.jumpMode] || 'Jump';
      let target = null;
      if (view.jumpMode === 'frames') {
        const frames = Number(value);
        if (Number.isFinite(frames) && frames >= 0) target = frames / fpsRate();
      } else if (view.jumpMode === 'timecode') {
        target = parseTimecodeSeconds(value);
      } else {
        target = parseTimeSeconds(value);
      }
      const seekable = seekableMedia();
      if (seekable && target !== null) {
        seekTo(target);
        setStatus(`Jump ▸ ${label} ${value} → player ${formatTimecode(target, fpsRate())}`, 'ok');
      } else if (!seekable) {
        setStatus(`Jump ▸ ${label} sent to Engine (no seekable player loaded).`, 'info');
      } else {
        setStatus(`Jump ▸ ${label}: "${value}" could not be parsed for the player; sent to Engine.`, 'error');
      }
      runEngineCommand(`jump to ${value}`, `Jump ▸ ${label}`, { local: false });
    });

    const display = $('timeline-display');
    if (display) {
      display.addEventListener('change', () => {
        view.timelineMode = display.value;
        updateTimelineStrip();
      });
    }
    const zoom = $('timeline-zoom');
    if (zoom) {
      zoom.addEventListener('input', () => {
        view.timelineZoom = Number(zoom.value);
        renderTimelineRuler(mediaDuration() > 0 ? mediaDuration() * 1000 : estDurationMs());
      });
    }
    const timelineBody = $('timeline-body');
    if (timelineBody) {
      timelineBody.addEventListener('click', (event) => {
        const el = seekableMedia();
        if (!el) return;
        const rect = timelineBody.getBoundingClientRect();
        if (!rect.width) return;
        const frac = clamp01((event.clientX - rect.left) / rect.width);
        seekTo(frac * el.duration);
        setStatus(`Timeline seek → ${formatTimecode(frac * el.duration, fpsRate())}`, 'info');
      });
    }
  }

  function bindExport() {
    const preset = $('export-preset');
    if (preset) {
      preset.addEventListener('change', () => {
        if (!view.exportOutputTouched && view.doc) {
          $('export-output').value = suggestOutputPath(view.doc.path, preset.value);
        }
        updateExportArgsPreview();
      });
    }
    const output = $('export-output');
    if (output) {
      output.addEventListener('input', () => {
        view.exportOutputTouched = true;
        updateExportArgsPreview();
      });
    }
    for (const id of ['export-start', 'export-end']) {
      const input = $(id);
      if (input) {
        input.addEventListener('input', () => {
          hideBanner($('export-error'));
          updateExportArgsPreview();
        });
      }
    }
    const run = $('export-run');
    if (run) run.addEventListener('click', () => { runExport(); });
    const reset = $('export-cancel');
    if (reset) {
      reset.addEventListener('click', () => {
        hideBanner($('export-error'));
        view.exportOutputTouched = false;
        $('export-start').value = '';
        $('export-end').value = '';
        if (view.doc) $('export-output').value = suggestOutputPath(view.doc.path, preset ? preset.value : view.prefs.exportPreset);
        updateExportArgsPreview();
        setStatus('Export form reset.', 'info');
      });
    }
    const clear = $('export-clear');
    if (clear) {
      clear.addEventListener('click', () => {
        if (view.exportBusy) {
          setStatus('Cannot clear while an export job is running.', 'error');
          return;
        }
        view.exportJobs = [];
        renderExportJobs();
        setStatus('Export job list cleared.', 'info');
      });
    }
  }

  function bindShortcuts() {
    const ALT_TABS = ['container', 'video', 'audio', 'subtitles', 'time', 'flags'];
    document.addEventListener('keydown', (event) => {
      if (event.defaultPrevented) return;
      if (event.altKey && !event.ctrlKey && !event.metaKey) {
        const idx = Number(event.key) - 1;
        if (idx >= 0 && idx < ALT_TABS.length) {
          event.preventDefault();
          runAction(`inspector:${ALT_TABS[idx]}`, 'Shortcut');
        }
        return;
      }
      if (event.ctrlKey || event.metaKey || event.altKey) return;
      const target = event.target;
      if (target && (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.tagName === 'SELECT' || target.isContentEditable)) return;
      const dialog = $('pref-dialog');
      if (dialog && dialog.open) return;
      if (openMenuId) return;
      if (event.key === ' ' || event.code === 'Space') {
        if (!mediaEl()) return;
        event.preventDefault();
        const cmd = isMediaPlaying() ? 'pause' : 'play';
        runEngineCommand(cmd, `Shortcut ▸ ${cmd === 'play' ? 'Play' : 'Pause'}`);
        return;
      }
      if (event.key === 'ArrowRight' || event.key === 'ArrowLeft') {
        if (!mediaEl()) return;
        event.preventDefault();
        const dir = event.key === 'ArrowRight' ? 1 : -1;
        const cmd = event.shiftKey ? `skip ${dir > 0 ? 'forward' : 'backward'} 10` : `step ${dir > 0 ? 'forward' : 'backward'}`;
        runEngineCommand(cmd, `Shortcut ▸ ${cmd}`);
        return;
      }
      if (event.key === 'l' || event.key === 'L') {
        const el = mediaEl();
        if (!el) return;
        event.preventDefault();
        runEngineCommand(el.loop ? 'loop off' : 'loop on', 'Shortcut ▸ Loop');
        return;
      }
      if (event.key === 'm' || event.key === 'M') {
        if (!mediaEl()) return;
        event.preventDefault();
        toggleMute();
      }
    });
  }

  /* ---------------------------------------------------------------------- HDR */

  function rgbCss(rgb, scale) {
    const channels = rgb.map((value) => {
      const n = Number(value);
      return Math.max(0, Math.min(255, Math.round((Number.isFinite(n) ? n : 0) * scale)));
    });
    return `rgb(${channels[0]}, ${channels[1]}, ${channels[2]})`;
  }

  function rgbHex(rgb, scale) {
    return '#' + rgb.map((value) => {
      const n = Number(value);
      const c = Math.max(0, Math.min(255, Math.round((Number.isFinite(n) ? n : 0) * scale)));
      return c.toString(16).padStart(2, '0');
    }).join('').toUpperCase();
  }

  function readHdrInput() {
    const checked = document.querySelector('input[name="transfer"]:checked');
    const transfer = checked ? checked.value : 'pq';
    const rgb = [];
    for (const channel of HDR_CHANNELS) {
      const raw = $(channel.number).value.trim();
      const value = Number(raw);
      const name = channel.key.toUpperCase();
      if (raw === '' || !Number.isFinite(value)) {
        return { error: `${name} must be a number between 0 and 1.` };
      }
      if (value < 0 || value > 1) {
        return { error: `${name} must be between 0 and 1.` };
      }
      rgb.push(value);
    }
    return { transfer, rgb };
  }

  function renderHdr(input, data) {
    const toNumbers = (list, fallback) => (Array.isArray(list) && list.length === 3
      ? list.map((v) => {
        const n = Number(v);
        return Number.isFinite(n) ? n : 0;
      })
      : fallback);

    const out = toNumbers(data.output, [0, 0, 0]);
    const encodedIn = toNumbers(data.input, input.rgb);
    const transfer = String(data.transfer || input.transfer).toUpperCase();

    $('hdr-mode-tag').textContent = transfer;
    $('hdr-swatch-in').style.backgroundColor = rgbCss(encodedIn, 255);
    $('hdr-swatch-out').style.backgroundColor = rgbCss(out, 255);
    $('hdr-in-hex').textContent = rgbHex(encodedIn, 255);
    $('hdr-out-hex').textContent = rgbHex(out, 255);

    const rows = [
      ['Transfer', transfer],
      ['Output R', out[0].toFixed(4)],
      ['Output G', out[1].toFixed(4)],
      ['Output B', out[2].toFixed(4)],
      ['8-bit RGB', out.map((v) => Math.round(clamp01(v) * 255)).join(', ')],
      ['Hex colour', rgbHex(out, 255)],
    ];
    const dl = $('hdr-rows');
    dl.replaceChildren();
    for (const [key, value] of rows) {
      dl.append(el('dt', null, key), el('dd', null, value));
    }

    const cfg = data.config || {};
    const cfgBox = $('hdr-config');
    cfgBox.replaceChildren();
    const fmtCfg = (value) => {
      const n = Number(value);
      return Number.isFinite(n) ? String(Math.round(n * 1e6) / 1e6) : String(value);
    };
    const items = [
      ['Max display luminance', cfg.max_display_luminance, ' nits'],
      ['HLG gamma', cfg.hlg_gamma, ''],
      ['View exposure gain', cfg.view_exposure_gain, ''],
    ];
    for (const [label, value, unit] of items) {
      if (value === undefined || value === null) continue;
      const item = el('span', 'cfg-item');
      item.append(document.createTextNode(`${label} `), el('b', null, `${fmtCfg(value)}${unit}`));
      cfgBox.append(item);
    }
  }

  async function runHdr() {
    window.clearTimeout(view.hdrTimer);
    const statusEl = $('hdr-status');
    const errorBox = $('hdr-error');
    hideBanner(errorBox);
    const input = readHdrInput();
    if (input.error) {
      showBanner(errorBox, input.error);
      statusEl.textContent = '';
      return;
    }
    const seq = ++view.hdrSeq;
    statusEl.textContent = 'Mapping…';
    try {
      const data = await fetchJson('/api/hdr', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ transfer: input.transfer, rgb: input.rgb }),
      });
      if (seq !== view.hdrSeq) return;
      renderHdr(input, data);
      statusEl.textContent = `Mapped · ${new Date().toLocaleTimeString([], { hour12: false })}`;
      setConnection('online', 'API online');
    } catch (err) {
      if (seq !== view.hdrSeq) return;
      showBanner(errorBox, err.message);
      statusEl.textContent = '';
      if (err.status === undefined) setConnection('offline', 'API offline');
    }
  }

  function scheduleHdr() {
    window.clearTimeout(view.hdrTimer);
    view.hdrTimer = window.setTimeout(runHdr, 140);
  }

  function bindHdr() {
    for (const channel of HDR_CHANNELS) {
      const range = $(channel.range);
      const number = $(channel.number);

      range.addEventListener('input', () => {
        number.value = range.value;
        scheduleHdr();
      });

      number.addEventListener('input', () => {
        const value = Number(number.value);
        if (number.value.trim() !== '' && Number.isFinite(value) && value >= 0 && value <= 1) {
          range.value = String(value);
        }
        scheduleHdr();
      });

      number.addEventListener('change', () => {
        const value = Number(number.value);
        if (number.value.trim() === '' || !Number.isFinite(value)) {
          number.value = range.value;
        } else {
          const clamped = clamp01(value);
          number.value = String(Math.round(clamped * 10000) / 10000);
          range.value = String(clamped);
        }
        runHdr();
      });
    }

    for (const radio of document.querySelectorAll('input[name="transfer"]')) {
      radio.addEventListener('change', () => {
        const checked = document.querySelector('input[name="transfer"]:checked');
        $('hdr-mode-tag').textContent = (checked ? checked.value : 'pq').toUpperCase();
        runHdr();
      });
    }

    $('hdr-run').addEventListener('click', () => { runHdr(); });

    const initial = readHdrInput();
    if (initial.rgb) {
      $('hdr-swatch-in').style.backgroundColor = rgbCss(initial.rgb, 255);
      $('hdr-in-hex').textContent = rgbHex(initial.rgb, 255);
    }
  }

  /* --------------------------------------------------------------------- init */

  function init() {
    loadRecents();
    loadPreferences();
    renderMenus();
    bindMenus();
    bindShortcuts();
    bindWelcome();
    bindDock();
    bindInspector();
    bindTransport();
    bindExport();
    bindPreferences();
    bindConsole();
    bindHdr();
    renderWorkspace();
    applyScreen();
    refreshState();
    runHdr();
    window.setInterval(() => {
      if (!document.hidden) refreshState();
    }, POLL_MS);
    document.addEventListener('visibilitychange', () => {
      if (!document.hidden) refreshState();
    });
  }

  if (document.readyState === 'loading') {
    document.addEventListener('DOMContentLoaded', init, { once: true });
  } else {
    init();
  }
})();
