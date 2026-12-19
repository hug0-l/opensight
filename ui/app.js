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
    watchGrowing: false,
    updateAuto: false,
    lastUpdateCheck: 0,
    hwDecode: false,
    hwRender: false,
    reducedScale: false,
    decodeScale: 100,
    logTransfer: false,
    externalAudioLock: false,
    drcMode: 'off',
    drcCut: 0,
    drcBoost: 0,
  };
  const DECODE_SCALES = [100, 75, 50, 25];
  const DRC_MODES = ['off', 'light', 'standard', 'heavy'];
  const PLAYBACK_SPEEDS = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2];
  const EXPORT_PRESETS = ['copy', 'mp4-h264-aac', 'webm-vp9-opus'];
  const ITUNES_PROFILES = [
    { tag: 0, name: 'Music Video (NTSC)' },
    { tag: 1, name: 'Music Video (PAL)' },
    { tag: 2, name: 'Music Video (HD)' },
    { tag: 3, name: 'Television (NTSC)' },
    { tag: 4, name: 'Television (PAL)' },
    { tag: 5, name: 'Television (HD)' },
    { tag: 6, name: 'Film (NTSC)' },
    { tag: 7, name: 'Film (PAL)' },
    { tag: 8, name: 'Film (HD)' },
  ];
  const COLOR_LABELS = {
    primaries: { bt709: 'BT.709', bt601: 'BT.601', bt2020: 'BT.2020', smpte240m: 'SMPTE 240M', generic_film: 'Generic Film', dci_p3: 'DCI-P3' },
    matrix: { bt709: 'BT.709', bt601: 'BT.601', bt2020nc: 'BT.2020 non-constant luminance', bt2020c: 'BT.2020 constant luminance', rgb: 'RGB', smpte240m: 'SMPTE 240M' },
    transfer: { bt709: 'BT.709', srgb: 'sRGB', smpte2084: 'SMPTE ST 2084 (PQ)', 'arib-std-b67': 'ARIB STD-B67 (HLG)', smpte170m: 'SMPTE 170M' },
    range: { limited: 'Limited', full: 'Full' },
  };
  const SIGNAL_FPS = [23.976, 24, 25, 29.97, 30, 50, 59.94, 60];
  const SIGNAL_PIXFMT = ['yuv420p', 'yuv422p', 'yuv444p'];
  const SIGNAL_FIELD = ['progressive', 'tff', 'bff'];
  const SIGNAL_COLOR = ['bt709', 'bt601', 'bt2020'];
  const SIGNAL_RANGE = ['limited', 'full'];
  const SIGNAL_TRANSFER = ['bt709', 'srgb', 'smpte2084', 'arib-std-b67'];
  const SIGNAL_PATTERNS = ['bars', 'gradient', 'checker', 'solid'];
  const SIGNAL_OVERLAYS = ['frame_counter', 'moving_rectangle', 'noise', 'random_rectangles', 'picture_properties', 'timecode', 'qr'];
  const SIGNAL_RATES = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 96000];
  const SIGNAL_AUDIO_FORMATS = ['pcm_s16le', 'pcm_s24le', 'pcm_f32le'];
  const SIGNAL_AUDIO_CONTENTS = ['tone', 'sweep', 'silence', 'noise'];
  const SIGNAL_MAX_SECONDS = 600;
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
      { label: 'New Test Signal…', action: 'new-test-signal', chord: 'Ctrl+N' },
      { group: 'Document' },
      { label: 'Close Window', command: 'close window', chord: 'Ctrl+W' },
      { label: 'Stop Server', command: 'stop server' },
      { label: 'Add Metadata…', action: 'add-metadata' },
      { label: 'iTunes Store Package…', action: 'itunes-package' },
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
      { label: 'Export Progress…', action: 'export-progress' },
      { label: 'Show HDR Calculator', action: 'dock:hdr' },
      { label: 'Show Engine Console', action: 'dock:console' },
    ] },
    { id: 'help', label: 'Help', items: [
      { label: 'Version', command: 'version' },
      { label: 'Gather Support Information…', action: 'support-info' },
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
    edits: null,
    hwaccel: null,
    hwaccelChecked: false,
    prefTab: 'general',
    watchStamp: '',
    watchBusy: false,
    chapterEdit: null,
    flagEdit: null,
    itunesDraft: null,
    itunesReport: null,
    itunesBuild: null,
    exportConfirm: null,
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

  async function postJson(url, body, signal) {
    const opts = {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(body),
    };
    if (signal) opts.signal = signal;
    return fetchJson(url, opts);
  }

  function defaultEdits() {
    return {
      clean_aperture: null,
      pixel_aspect_ratio: null,
      color: {},
      video_language: null,
      audio: {},
      subtitle: {},
      trim: {},
      chapters: [],
      flags: [],
      metadata: [],
      export_overrides: {},
    };
  }

  function currentEdits() {
    if (!view.edits || typeof view.edits !== 'object') view.edits = defaultEdits();
    const e = view.edits;
    if (!e.color || typeof e.color !== 'object') e.color = {};
    if (!e.audio || typeof e.audio !== 'object') e.audio = {};
    if (!e.subtitle || typeof e.subtitle !== 'object') e.subtitle = {};
    if (!e.trim || typeof e.trim !== 'object') e.trim = {};
    if (!Array.isArray(e.chapters)) e.chapters = [];
    if (!Array.isArray(e.flags)) e.flags = [];
    if (!Array.isArray(e.metadata)) e.metadata = [];
    if (!e.export_overrides || typeof e.export_overrides !== 'object') e.export_overrides = {};
    return e;
  }

  function currentOverrides() {
    const ov = currentEdits().export_overrides;
    return ov && typeof ov === 'object' ? ov : {};
  }

  function audioEdit(index) {
    const edits = currentEdits();
    const item = edits.audio[String(index)];
    return item && typeof item === 'object' ? item : {};
  }

  function subtitleEdit() {
    return currentEdits().subtitle || {};
  }

  function openDialog(id) {
    const dialog = typeof id === 'string' ? $(id) : id;
    if (!dialog) return;
    if (typeof dialog.showModal === 'function') {
      if (!dialog.open) dialog.showModal();
    } else {
      dialog.setAttribute('open', '');
    }
  }

  function closeDialog(id) {
    const dialog = typeof id === 'string' ? $(id) : id;
    if (!dialog) return;
    if (typeof dialog.close === 'function') {
      if (dialog.open) dialog.close();
    } else {
      dialog.removeAttribute('open');
    }
  }

  function dialogIsOpen(dialog) {
    return !!(dialog && (dialog.open || dialog.hasAttribute('open')));
  }

  async function documentEdit(payload, label, onSuccess) {
    try {
      const data = await postJson('/api/document/edit', payload);
      view.edits = data.edits || view.edits;
      await refreshState();
      setStatus(label || `Document edit applied (${payload.field})`, 'ok');
      if (typeof onSuccess === 'function') onSuccess(data);
      return data;
    } catch (err) {
      setStatus(`Edit failed: ${err.message}`, 'error');
      return null;
    }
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
    if (typeof raw.watchGrowing === 'boolean') p.watchGrowing = raw.watchGrowing;
    if (typeof raw.updateAuto === 'boolean') p.updateAuto = raw.updateAuto;
    if (isFiniteNumber(raw.lastUpdateCheck) && raw.lastUpdateCheck >= 0) p.lastUpdateCheck = raw.lastUpdateCheck;
    if (typeof raw.hwDecode === 'boolean') p.hwDecode = raw.hwDecode;
    if (typeof raw.hwRender === 'boolean') p.hwRender = raw.hwRender;
    if (typeof raw.reducedScale === 'boolean') p.reducedScale = raw.reducedScale;
    if (DECODE_SCALES.includes(Number(raw.decodeScale))) p.decodeScale = Number(raw.decodeScale);
    if (typeof raw.logTransfer === 'boolean') p.logTransfer = raw.logTransfer;
    if (typeof raw.externalAudioLock === 'boolean') p.externalAudioLock = raw.externalAudioLock;
    if (DRC_MODES.includes(raw.drcMode)) p.drcMode = raw.drcMode;
    if (isFiniteNumber(raw.drcCut)) p.drcCut = Math.min(18, Math.max(0, Math.round(raw.drcCut)));
    if (isFiniteNumber(raw.drcBoost)) p.drcBoost = Math.min(18, Math.max(0, Math.round(raw.drcBoost)));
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
    if (view.prefs.externalAudioLock) {
      media.muted = false;
      try { media.volume = 1; } catch (_) { /* ignore */ }
    }
    applyAudioPrefs();
  }

  function drcGainDb() {
    const modeGain = { off: 0, light: 1, standard: 2, heavy: 3.5 }[view.prefs.drcMode] || 0;
    // DRC cut/boost trim the output gain; the mode contributes a fixed make-up gain when active.
    return (view.prefs.drcBoost - view.prefs.drcCut) + modeGain;
  }

  function applyAudioPrefs() {
    const audio = view.audio;
    if (audio && audio.drcGain && audio.ctx) {
      const db = drcGainDb();
      const gain = Math.pow(10, db / 20);
      try { audio.drcGain.gain.setTargetAtTime(gain, audio.ctx.currentTime, 0.02); } catch (_) { /* ignore */ }
    }
    if (view.prefs.externalAudioLock) {
      const media = mediaEl();
      if (media) {
        if (media.muted) media.muted = false;
        try { media.volume = 1; } catch (_) { /* ignore */ }
      }
    }
  }

  function formatLastChecked(ts) {
    if (!isFiniteNumber(ts) || ts <= 0) return 'Never';
    try {
      return new Date(ts).toLocaleString([], {
        year: 'numeric', month: 'short', day: '2-digit', hour: '2-digit', minute: '2-digit',
      });
    } catch (_) {
      return new Date(ts).toISOString();
    }
  }

  function switchPrefTab(tab) {
    view.prefTab = ['general', 'update', 'display', 'audio'].includes(tab) ? tab : 'general';
    for (const button of document.querySelectorAll('.pref-tab')) {
      const active = button.dataset.prefTab === view.prefTab;
      button.classList.toggle('is-active', active);
      button.setAttribute('aria-selected', active ? 'true' : 'false');
    }
    for (const panel of document.querySelectorAll('.pref-panel')) {
      panel.hidden = panel.dataset.prefPanel !== view.prefTab;
    }
    if (view.prefTab === 'display' && !view.hwaccelChecked) loadHwaccelAvailability();
  }

  function hwaccelSummary(data) {
    const encoders = data && Array.isArray(data.encoders) ? data.encoders : [];
    const usableHw = encoders.filter((e) => e && e.usable === true && e.vendor && e.vendor !== 'cpu');
    const choices = data && data.choices && typeof data.choices === 'object' ? data.choices : {};
    const hwNames = [];
    for (const codec of Object.keys(choices)) {
      const list = choices[codec] && Array.isArray(choices[codec].hardware) ? choices[codec].hardware : [];
      for (const item of list) {
        if (item && typeof item.encoder === 'string' && !hwNames.includes(item.encoder)) hwNames.push(item.encoder);
      }
    }
    const names = usableHw.length ? usableHw.map((e) => e.name).filter(Boolean) : hwNames;
    const unique = [...new Set(names)];
    return { available: unique.length > 0, names: unique };
  }

  function renderPrefDisplayAvailability() {
    const status = $('pref-hw-status');
    const decode = $('pref-hw-decode');
    const render = $('pref-hw-render');
    if (!status || !decode || !render) return;
    if (!view.hwaccelChecked) {
      status.textContent = 'Querying /api/hwaccel for hardware encoder availability…';
      return;
    }
    if (!view.hwaccel) {
      status.textContent = 'Hardware capability probe unavailable (/api/hwaccel did not respond) — CPU path only.';
      decode.disabled = true;
      render.disabled = true;
      return;
    }
    const info = hwaccelSummary(view.hwaccel);
    if (info.available) {
      status.textContent = `Hardware encoders available: ${info.names.join(', ')}. Toggles below are enabled.`;
      decode.disabled = false;
      render.disabled = false;
    } else {
      status.textContent = 'No usable hardware encoder detected on this machine — CPU encoding only; hardware toggles are disabled.';
      decode.disabled = true;
      render.disabled = true;
    }
  }

  async function loadHwaccelAvailability() {
    try {
      const data = await fetchJson('/api/hwaccel');
      view.hwaccel = data;
      view.hwaccelChecked = true;
    } catch (_) {
      view.hwaccel = null;
      view.hwaccelChecked = true;
    }
    renderPrefDisplayAvailability();
  }

  function populatePreferencesDialog() {
    const p = view.prefs;
    $('pref-loop').checked = !!p.loop;
    $('pref-speed').value = String(p.speed);
    $('pref-overlays').checked = !!p.overlays;
    $('pref-export-preset').value = p.exportPreset;
    $('pref-export-dir').value = p.exportDir || '';
    $('pref-watch-growing').checked = !!p.watchGrowing;
    $('pref-update-auto').checked = !!p.updateAuto;
    $('pref-version').textContent = view.version ? `OpenSight ${view.version}` : 'OpenSight —';
    $('pref-last-checked').textContent = formatLastChecked(p.lastUpdateCheck);
    $('pref-hw-decode').checked = !!p.hwDecode;
    $('pref-hw-render').checked = !!p.hwRender;
    $('pref-reduced-scale').checked = !!p.reducedScale;
    $('pref-decode-scale').value = String(p.decodeScale);
    $('pref-log-transfer').checked = !!p.logTransfer;
    $('pref-external-audio-lock').checked = !!p.externalAudioLock;
    $('pref-drc-mode').value = p.drcMode;
    $('pref-drc-cut').value = String(p.drcCut);
    $('pref-drc-boost').value = String(p.drcBoost);
    $('pref-drc-cut-out').textContent = `${p.drcCut} dB`;
    $('pref-drc-boost-out').textContent = `${p.drcBoost} dB`;
    renderPrefDisplayAvailability();
  }

  function openPreferences() {
    const dialog = $('pref-dialog');
    if (!dialog) return;
    populatePreferencesDialog();
    switchPrefTab(view.prefTab || 'general');
    if (typeof dialog.showModal === 'function') {
      if (!dialog.open) dialog.showModal();
    } else {
      dialog.setAttribute('open', '');
    }
    renderPrefDisplayAvailability();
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
    const oldScaleKey = JSON.stringify(frameScaleSpec());
    const speed = Number($('pref-speed').value);
    const preset = $('pref-export-preset').value;
    const hwAvailable = !!(view.hwaccel && hwaccelSummary(view.hwaccel).available);
    const hwChecked = !!view.hwaccelChecked;
    view.prefs = normalizePrefs({
      loop: $('pref-loop').checked,
      speed: PLAYBACK_SPEEDS.includes(speed) ? speed : DEFAULT_PREFS.speed,
      overlays: $('pref-overlays').checked,
      exportPreset: EXPORT_PRESETS.includes(preset) ? preset : DEFAULT_PREFS.exportPreset,
      exportDir: $('pref-export-dir').value.trim(),
      watchGrowing: $('pref-watch-growing').checked,
      updateAuto: $('pref-update-auto').checked,
      lastUpdateCheck: view.prefs.lastUpdateCheck || 0,
      hwDecode: hwChecked ? (hwAvailable && $('pref-hw-decode').checked) : !!view.prefs.hwDecode,
      hwRender: hwChecked ? (hwAvailable && $('pref-hw-render').checked) : !!view.prefs.hwRender,
      reducedScale: $('pref-reduced-scale').checked,
      decodeScale: Number($('pref-decode-scale').value),
      logTransfer: $('pref-log-transfer').checked,
      externalAudioLock: $('pref-external-audio-lock').checked,
      drcMode: $('pref-drc-mode').value,
      drcCut: Number($('pref-drc-cut').value),
      drcBoost: Number($('pref-drc-boost').value),
    });
    savePreferences();
    view.overlays = !!view.prefs.overlays;
    view.exportOutputTouched = false;
    closePreferences();
    applyPlaybackPrefs();
    renderOverlays();
    syncExportForm(true);
    updateTransportState();
    const newScaleKey = JSON.stringify(frameScaleSpec());
    if (view.doc && oldScaleKey !== newScaleKey && view.media && ['video', 'audio', 'frame', 'image'].includes(view.media.kind)) {
      // Decode scale affects /api/media scaled playback URLs and /api/frame previews.
      renderStage();
    }
    setStatus(`Preferences saved — loop ${view.prefs.loop ? 'on' : 'off'}, speed ${view.prefs.speed}×, preset ${view.prefs.exportPreset}, watch ${view.prefs.watchGrowing ? 'on' : 'off'}`, 'ok');
  }

  async function checkForUpdates() {
    const status = $('pref-update-status');
    try {
      const data = await fetchJson('/api/state');
      if (data.version) setVersion(data.version);
      view.prefs.lastUpdateCheck = Date.now();
      savePreferences();
      $('pref-version').textContent = `OpenSight ${view.version || data.version || '—'}`;
      $('pref-last-checked').textContent = formatLastChecked(view.prefs.lastUpdateCheck);
      if (status) status.textContent = `OpenSight ${view.version || data.version || '—'} is the local build — no network update service is configured.`;
      setStatus(`Update check: OpenSight ${view.version || data.version || '—'} is current (local build, offline).`, 'info');
    } catch (err) {
      if (status) status.textContent = `Update check failed: ${err.message}`;
      setStatus(`Update check failed: ${err.message}`, 'error');
    }
  }

  function bindPreferences() {
    const dialog = $('pref-dialog');
    if (!dialog) return;
    $('pref-cancel').addEventListener('click', closePreferences);
    $('pref-form').addEventListener('submit', (event) => {
      event.preventDefault();
      savePreferencesFromDialog();
    });
    for (const button of document.querySelectorAll('.pref-tab')) {
      button.addEventListener('click', () => switchPrefTab(button.dataset.prefTab));
    }
    const check = $('pref-update-check');
    if (check) check.addEventListener('click', checkForUpdates);
    const cut = $('pref-drc-cut');
    const boost = $('pref-drc-boost');
    if (cut) cut.addEventListener('input', () => { $('pref-drc-cut-out').textContent = `${cut.value} dB`; });
    if (boost) boost.addEventListener('input', () => { $('pref-drc-boost-out').textContent = `${boost.value} dB`; });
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
    // Read-only value pill. Rows marked `live` are changed through the Edit-mode
    // controls; all other fields stay read-only pills with a clear read-only badge.
    const options = opts || {};
    const text = value === null || value === undefined || value === '' ? '—' : String(value);
    const pill = el('span', 'pill', text);
    if (options.editable === true && !options.live) {
      pill.title = options.label
        ? `${options.label} — read-only (not writable by the native probes)`
        : 'read-only';
    } else if (options.live) {
      pill.title = options.label ? `${options.label} — editable in Edit mode` : 'editable in Edit mode';
    }
    return pill;
  }

  function inspRow(label, value, opts) {
    const options = opts || {};
    const row = el('div', 'insp-row' + (options.sub ? ' is-sub' : ''));
    row.append(el('span', 'insp-label', `${label}:`));
    const cell = el('div', 'insp-value');
    if (options.node instanceof Node) cell.append(options.node);
    else cell.append(valueNode(value, { label, editable: options.editable === true || options.live === true, live: options.live === true }));
    if (options.badge) cell.append(conflictBadge(options.badge));
    if (view.inspectorMode === 'edit') {
      if (options.live === true) {
        // Backed by /api/document/edit (or an Engine command) — really editable.
        cell.append(dpropertyBadge(dpropertyEditability(1, 0)));
      } else if (options.editable === true) {
        const hasValue = value !== null && value !== undefined && value !== '';
        // Native probe-backed cells are read-only (flags +0xc4 bit 0 = 1).
        cell.append(dpropertyBadge(dpropertyEditability(hasValue ? 1 : 0, 1)));
      }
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
      if (!act.command && !act.action) continue; // only real Engine/UI-backed actions are rendered
      const button = el('button', 'icon-btn');
      button.type = 'button';
      button.title = act.title || act.label || act.command || act.action;
      button.setAttribute('aria-label', act.title || act.label || act.command || act.action);
      button.append(svgIcon(act.icon || 'sliders'));
      if (act.command) {
        button.dataset.command = act.command;
        button.dataset.enginelabel = act.label || act.title || act.command;
      } else {
        button.dataset.uiAction = act.action;
      }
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
          const rowClick = (event) => {
            if (event.target && event.target.closest && event.target.closest('input, select, button, textarea, a')) return;
            spec.onClick(event);
          };
          tr.addEventListener('click', rowClick);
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
      body.append(el('div', 'insp-mode-note', 'Edit mode — controls with an Edit panel below the section send real document edits (/api/document/edit or Engine commands). Fields marked Read-only cannot be mutated by this build: their dashed badge follows DProperty (IsReadOnly is bit 0 of flags at +0xc4, Populated is the byte at +0xc0).'));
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
    const editState = currentEdits();
    for (let i = 0; i < editState.metadata.length; i += 1) {
      const entry = editState.metadata[i] || {};
      const valueWrap = el('span', 'meta-user-value');
      valueWrap.append(el('span', null, entry.value === undefined || entry.value === null || entry.value === '' ? '—' : String(entry.value)));
      const remove = el('button', 'row-btn is-danger', 'Remove');
      remove.type = 'button';
      remove.dataset.metadataRemove = String(i);
      remove.title = `Remove session metadata "${entry.name || entry.key || i}"`;
      valueWrap.append(remove);
      metaRows.push([`${entry.name || entry.key || `Metadata ${i + 1}`} [${entry.key || ''}] (session)`, valueWrap]);
    }
    const meta = inspSection('Metadata', {
      actions: [{ icon: 'plus', action: 'add-metadata', label: 'Add Metadata…', title: 'Add Metadata… (session metadata entry)' }],
    });
    meta.body.append(buildTable('FileTabMetadataTable', ['Key', 'Value'], metaRows, { empty: 'No container metadata reported.' }));
    meta.body.append(el('p', 'insp-note', 'Metadata entries marked (session) are added through the Add Metadata dialog and live in the GUI session; they are not written into the media file.'));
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
    const editState = currentEdits();
    const cedit = editState.color || {};
    const probeVt = Array.isArray(doc.videoTracks) && doc.videoTracks[0] && typeof doc.videoTracks[0] === 'object' ? doc.videoTracks[0] : null;
    const colorSpaceText = cedit.matrix
      ? (COLOR_LABELS.matrix[cedit.matrix] || cedit.matrix)
      : colour
        ? (isFiniteNumber(colour.matrix) ? (colour.matrix === 0 ? 'RGB' : 'YCbCr (YUV)') : colourType)
        : null;
    const primariesText = cedit.primaries
      ? (COLOR_LABELS.primaries[cedit.primaries] || cedit.primaries)
      : colour ? colourValueText(colour.primaries, colour.primariesName) : null;
    const matrixText = cedit.matrix
      ? (COLOR_LABELS.matrix[cedit.matrix] || cedit.matrix)
      : colour ? colourValueText(colour.matrix, colour.matrixName) : null;
    const transferText = cedit.transfer
      ? (COLOR_LABELS.transfer[cedit.transfer] || cedit.transfer)
      : colour ? colourValueText(colour.transfer, colour.transferName) : null;
    const rangeText = cedit.range
      ? (COLOR_LABELS.range[cedit.range] || cedit.range)
      : colour && typeof colour.fullRange === 'boolean' ? (colour.fullRange ? 'Full' : 'Limited') : null;
    const ca = editState.clean_aperture && typeof editState.clean_aperture === 'object' ? editState.clean_aperture : null;
    const cleanApertureText = ca ? `L ${ca.left} · T ${ca.top} · R ${ca.right} · B ${ca.bottom}` : null;
    const parEdit = editState.pixel_aspect_ratio && typeof editState.pixel_aspect_ratio === 'object' ? editState.pixel_aspect_ratio : null;
    const probePar = probeVt && probeVt.pixelAspect && isFiniteNumber(probeVt.pixelAspect.hSpacing)
      ? `${probeVt.pixelAspect.hSpacing}:${probeVt.pixelAspect.vSpacing}` : null;
    const parText = parEdit ? (parEdit.label || `${parEdit.h}:${parEdit.v}`) : probePar;
    const videoLangText = editState.video_language
      || (probeVt && typeof probeVt.language === 'string' && probeVt.language ? probeVt.language : null);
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
    if (cedit.transfer) {
      if (cedit.transfer === 'smpte2084') { hdrBadgeText = 'HDR'; dynamicRangeText = 'HDR · PQ (SMPTE ST 2084)'; }
      else if (cedit.transfer === 'arib-std-b67') { hdrBadgeText = 'HDR'; dynamicRangeText = 'HDR · HLG (ARIB STD-B67)'; }
      else dynamicRangeText = cedit.transfer === 'srgb' ? 'SDR · sRGB' : 'SDR · BT.709';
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
    const ov = editState.export_overrides && typeof editState.export_overrides === 'object' ? editState.export_overrides : {};
    const overrideCodecText = typeof ov.codec === 'string' && ov.codec
      ? `${codecText || 'probe'} → export ${ov.codec} (session override)` : codecText;
    const overrideBitrateText = typeof ov.bitrate === 'string' && ov.bitrate
      ? `${bitrateText ? `${bitrateText} → ` : ''}export ${ov.bitrate} (session override)` : bitrateText;
    const probeBitDepth = probeVt && isFiniteNumber(probeVt.bitDepth) ? `${probeVt.bitDepth}-bit` : null;
    const bitDepthText = isFiniteNumber(ov.bit_depth) ? `${ov.bit_depth}-bit (session override)` : probeBitDepth;
    const probeChroma = probeVt && typeof probeVt.chromaSubsampling === 'string' && probeVt.chromaSubsampling ? probeVt.chromaSubsampling : null;
    const chromaText = typeof ov.chroma_subsampling === 'string' && ov.chroma_subsampling ? `${ov.chroma_subsampling} (session override)` : probeChroma;
    const probeAlpha = probeVt && probeVt.alphaCapable === true ? 'Available (probe)' : null;
    const alphaText = typeof ov.alpha_channel === 'boolean'
      ? (ov.alpha_channel ? 'Enabled (session override)' : 'Disabled (session override)') : probeAlpha;
    const durationTextFinal = isFiniteNumber(ov.duration_ms) ? `${formatDuration(ov.duration_ms)} (session override)` : durationText;
    const rateTextFinal = isFiniteNumber(ov.frame_rate)
      ? `${ov.frame_rate} fps (session override)` : (exactFps ? rateText : null);

    const video = inspSection('Video', { actions: [] });
    video.body.append(
      inspRow('Format', overrideCodecText, { live: true }),
      inspRow('Bit Rate', overrideBitrateText, { live: true, badge: 'bit-rate' }),
      inspRow('Bit Depth', bitDepthText, { live: true, badge: 'bit-depth' }),
      inspRow('Chroma Subsampling', chromaText, { live: true, badge: 'chroma-subsampling' }),
      inspRow('Color Space', colorSpaceText, { live: true, badge: 'color-space' }),
      inspRow('Color Primaries', primariesText, { live: true, badge: 'color-primaries', sub: true }),
      inspRow('Matrix Coefficients', matrixText, { live: true, badge: 'matrix-coefficients', sub: true }),
      inspRow('Transfer Characteristics', transferText, { live: true, badge: 'transfer-characteristics', sub: true }),
      inspRow('Range', rangeText, { live: true, badge: 'range' }),
      inspRow('Dynamic Range', dynamicRangeText, { live: true, node: dynamicRangeNode }),
    );
    if (view.inspectorMode === 'edit') {
      video.body.append(
        inspRow('Mastering Display', null, { sub: true }),
        inspRow('Max Light Levels', null, { sub: true }),
      );
    }
    video.body.append(
      inspRow('Alpha Channel', alphaText, { live: true, badge: 'alpha-channel' }),
      inspRow('Language', videoLangText, { live: true, badge: 'language' }),
      inspRow('Duration', durationTextFinal, { live: true, badge: 'duration' }),
      inspRow('Rate', rateTextFinal, { live: true, badge: 'frame-rate-field-order' }),
      inspRow('Encoded Size', encodedSize),
      inspRow('Crop (L, T, R, B)', cropText, { live: true }),
      inspRow('Clean Aperture', cleanApertureText, { live: true, badge: 'clean-aperture' }),
      inspRow('Aspect Ratio', aspect ? (parText ? `${aspect} · PAR ${parText}` : aspect) : (parText ? `PAR ${parText}` : null), { live: true, badge: 'pixel-aspect-ratio' }),
      inspRow('Display Size', displaySize, { live: true }),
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

  function textField(value, label, placeholder) {
    const input = el('input');
    input.type = 'text';
    input.value = value === null || value === undefined ? '' : String(value);
    input.title = label;
    input.setAttribute('aria-label', label);
    if (placeholder) input.placeholder = placeholder;
    input.spellcheck = false;
    input.autocomplete = 'off';
    return input;
  }

  function selectField(label, options, value) {
    const select = el('select');
    select.title = label;
    select.setAttribute('aria-label', label);
    for (const [val, text] of options) {
      const option = el('option', null, text);
      option.value = val;
      if (String(val) === String(value === null || value === undefined ? '' : value)) option.selected = true;
      select.append(option);
    }
    return select;
  }

  function editPanel(kind, title) {
    const panel = el('div', 'insp-edit-panel');
    panel.dataset.editPanel = kind;
    panel.append(el('h5', null, title));
    const fields = el('div', 'edit-fields');
    panel.append(fields);
    return { panel, fields };
  }

  function applyButton(kind, label, title) {
    const button = el('button', 'btn btn-ghost btn-xs', label);
    button.type = 'button';
    button.dataset.docApply = kind;
    button.title = title;
    return button;
  }

  function applySessionFields(grid, keys) {
    const out = {};
    for (const key of keys) {
      const input = grid.querySelector(`[data-doc-field="${key}"]`);
      const raw = input ? String(input.value).trim() : '';
      if (!/^\d+$/.test(raw)) return null;
      const n = Number(raw);
      if (!Number.isSafeInteger(n) || n < 0) return null;
      out[key] = n;
    }
    return out;
  }

  async function applyDocEdit(button) {
    const panel = button.closest('[data-edit-panel]') || button.closest('.edit-grid') || button.closest('.insp-section');
    if (!panel) return;
    const kind = button.dataset.docApply;
    const label = button.title || 'Inspector edit';
    if (kind === 'reset') {
      await documentEdit({ field: 'reset' }, 'Session document edits reset');
      return;
    }
    if (kind === 'export_overrides_clear') {
      await documentEdit({ field: 'export_overrides', value: null }, 'Session export overrides cleared');
      return;
    }
    if (kind === 'export_overrides') {
      const value = {};
      for (const key of ['codec', 'bit_depth', 'chroma_subsampling', 'alpha_channel', 'container', 'audio_codec']) {
        const input = panel.querySelector(`[data-doc-field="${key}"]`);
        const raw = input ? String(input.value).trim() : '';
        if (raw === '') value[key] = null;
        else if (key === 'bit_depth') value[key] = Number(raw);
        else if (key === 'alpha_channel') value[key] = raw === 'true';
        else value[key] = raw;
      }
      const bitrateInput = panel.querySelector('[data-doc-field="bitrate"]');
      const bitrateRaw = bitrateInput ? String(bitrateInput.value).trim() : '';
      if (bitrateRaw && !/^\d+(\.\d+)?[kKmMgG]?$/.test(bitrateRaw)) {
        setStatus('Bitrate override must look like 800000, 5000k or 8M.', 'error');
        return;
      }
      value.bitrate = bitrateRaw || null;
      const audioBitrateInput = panel.querySelector('[data-doc-field="audio_bitrate"]');
      const audioBitrateRaw = audioBitrateInput ? String(audioBitrateInput.value).trim() : '';
      if (audioBitrateRaw && !/^\d+(\.\d+)?[kKmMgG]?$/.test(audioBitrateRaw)) {
        setStatus('Audio bitrate override must look like 128000, 128k or 1M.', 'error');
        return;
      }
      value.audio_bitrate = audioBitrateRaw || null;
      const scaleInput = panel.querySelector('[data-doc-field="scale"]');
      const scaleRaw = scaleInput ? String(scaleInput.value).trim() : '';
      if (scaleRaw && parseScaleFactor(scaleRaw) === null) {
        setStatus('Scale override must be a fraction like 1/2, a decimal factor in (0, 1] or a percentage like 50%.', 'error');
        return;
      }
      value.scale = scaleRaw || null;
      const fpsInput = panel.querySelector('[data-doc-field="frame_rate"]');
      const fpsRaw = fpsInput ? String(fpsInput.value).trim() : '';
      if (fpsRaw === '') value.frame_rate = null;
      else {
        const fps = Number(fpsRaw);
        if (!Number.isFinite(fps) || fps <= 0 || fps > 240) {
          setStatus('Frame rate override must be a number between 0 and 240.', 'error');
          return;
        }
        value.frame_rate = fps;
      }
      const durInput = panel.querySelector('[data-doc-field="duration_s"]');
      const durRaw = durInput ? String(durInput.value).trim() : '';
      if (durRaw === '') value.duration_ms = null;
      else {
        const secs = Number(durRaw);
        if (!Number.isFinite(secs) || secs <= 0 || secs > 86400) {
          setStatus('Duration override must be positive seconds (max 86400).', 'error');
          return;
        }
        value.duration_ms = Math.round(secs * 1000);
      }
      await documentEdit({ field: 'export_overrides', value }, 'Session export overrides applied');
      return;
    }
    if (kind === 'clean_aperture') {
      const values = applySessionFields(panel, ['left', 'top', 'right', 'bottom']);
      if (!values) {
        setStatus('Clean aperture needs four non-negative whole numbers.', 'error');
        return;
      }
      await documentEdit({ field: 'clean_aperture', value: values }, label);
      return;
    }
    if (kind === 'pixel_aspect_ratio') {
      const values = applySessionFields(panel, ['h', 'v']);
      if (!values || values.h < 1 || values.v < 1) {
        setStatus('Pixel aspect ratio needs two positive whole numbers (1..1000).', 'error');
        return;
      }
      await documentEdit({ field: 'pixel_aspect_ratio', value: values }, label);
      return;
    }
    if (kind === 'color') {
      const value = {};
      for (const key of ['primaries', 'matrix', 'transfer', 'range']) {
        const input = panel.querySelector(`[data-doc-field="${key}"]`);
        value[key] = input ? String(input.value) : '';
      }
      await documentEdit({ field: 'color', value }, label);
      return;
    }
    if (kind === 'video_language') {
      const input = panel.querySelector('[data-doc-field="language"]');
      const raw = input ? String(input.value).trim() : '';
      await documentEdit({ field: 'video_language', value: raw || null }, label);
      return;
    }
    if (kind === 'audio_language') {
      const index = Number(button.dataset.audioIndex);
      const input = panel.querySelector('[data-doc-field="language"]');
      const raw = input ? String(input.value).trim() : '';
      await documentEdit({ field: 'audio', index, value: { language: raw || null } }, label);
      return;
    }
    if (kind === 'subtitle') {
      const value = {};
      for (const key of ['language', 'encoding', 'timecode_format', 'start_timecode']) {
        const input = panel.querySelector(`[data-doc-field="${key}"]`);
        value[key] = input ? String(input.value).trim() : '';
      }
      await documentEdit({ field: 'subtitle', value }, label);
      return;
    }
    if (kind === 'trim-clear') {
      await documentEdit({ field: 'trim', value: null }, 'Session trim cleared');
      return;
    }
    if (kind === 'trim') {
      const parseMs = (key) => {
        const input = panel.querySelector(`[data-doc-field="${key}"]`);
        const raw = input ? String(input.value).trim() : '';
        if (raw === '') return null;
        const n = Number(raw);
        if (!Number.isFinite(n) || n < 0) return undefined;
        return Math.round(n * 1000);
      };
      const inMs = parseMs('in_ms');
      const outMs = parseMs('out_ms');
      if (inMs === undefined || outMs === undefined) {
        setStatus('Trim In and Out must be non-negative seconds.', 'error');
        return;
      }
      if (inMs !== null && outMs !== null && inMs >= outMs) {
        setStatus('Trim Out must be greater than Trim In.', 'error');
        return;
      }
      await documentEdit({ field: 'trim', value: { in_ms: inMs, out_ms: outMs } }, label);
      return;
    }
    if (kind === 'chapter-add' || kind === 'chapter-update') {
      const titleInput = $('chapter-title');
      const startInput = $('chapter-start');
      const title = titleInput ? titleInput.value.trim() : '';
      const startRaw = startInput ? startInput.value.trim() : '';
      const startSec = Number(startRaw);
      if (!title) { setStatus('Chapter title is required.', 'error'); return; }
      if (!Number.isFinite(startSec) || startSec < 0) { setStatus('Chapter start must be non-negative seconds.', 'error'); return; }
      const payload = { field: 'chapter', action: kind === 'chapter-update' ? 'update' : 'add', value: { title, start_ms: Math.round(startSec * 1000) } };
      if (kind === 'chapter-update') payload.index = view.chapterEdit;
      const ok = await documentEdit(payload, kind === 'chapter-update' ? `Chapter updated: ${title}` : `Chapter added: ${title}`);
      if (ok) {
        view.chapterEdit = null;
        await refreshState();
      }
      return;
    }
    if (kind === 'flag-add' || kind === 'flag-update') {
      const title = ($('flag-title') ? $('flag-title').value : '').trim();
      const details = ($('flag-details') ? $('flag-details').value : '').trim();
      const startRaw = $('flag-start') ? $('flag-start').value.trim() : '';
      const endRaw = $('flag-end') ? $('flag-end').value.trim() : '';
      const startSec = Number(startRaw === '' ? 'NaN' : startRaw);
      const endSec = Number(endRaw === '' ? 'NaN' : endRaw);
      const level = $('flag-level') ? $('flag-level').value : 'info';
      if (!title) { setStatus('Flag title is required.', 'error'); return; }
      if (!Number.isFinite(startSec) || startSec < 0 || !Number.isFinite(endSec) || endSec < startSec) {
        setStatus('Flag Start/End must be non-negative seconds with End >= Start.', 'error');
        return;
      }
      const payload = {
        field: 'flag',
        action: kind === 'flag-update' ? 'update' : 'add',
        value: { title, details, start_ms: Math.round(startSec * 1000), end_ms: Math.round(endSec * 1000), level },
      };
      if (kind === 'flag-update') payload.index = view.flagEdit;
      const ok = await documentEdit(payload, kind === 'flag-update' ? `Flag updated: ${title}` : `Flag added: ${title}`);
      if (ok) {
        view.flagEdit = null;
        await refreshState();
      }
    }
  }

  function renderVideoSessionEdit(body) {
    const video = engineVideo();
    const section = inspSection('Engine Session Edit', { actions: [] });
    section.body.append(el('p', 'insp-note', 'Live edits: these controls send Engine commands (video crop, video size, video revert) or /api/document/edit (clean aperture, pixel aspect ratio, colour values, video language). They update the session document in memory and are not written to the file.'));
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

    const editState = currentEdits();
    const ca = editState.clean_aperture && typeof editState.clean_aperture === 'object' ? editState.clean_aperture : { left: 0, top: 0, right: 0, bottom: 0 };
    const caPanel = editPanel('clean-aperture', 'Clean Aperture');
    for (const [key, label] of [['left', 'Left'], ['top', 'Top'], ['right', 'Right'], ['bottom', 'Bottom']]) {
      const input = numberField(ca[key] || 0, `Clean aperture ${label}`, 0);
      input.dataset.docField = key;
      input.min = '0';
      input.max = '16384';
      caPanel.fields.append(input);
    }
    caPanel.fields.append(applyButton('clean_aperture', 'Apply Clean Aperture', 'Apply Clean Aperture via /api/document/edit'));
    section.body.append(caPanel.panel);

    const par = editState.pixel_aspect_ratio && typeof editState.pixel_aspect_ratio === 'object' ? editState.pixel_aspect_ratio : { h: 1, v: 1 };
    const parPanel = editPanel('aspect-ratio', 'Pixel Aspect Ratio (h:v)');
    for (const [key, label] of [['h', 'PAR horizontal'], ['v', 'PAR vertical']]) {
      const input = numberField(par[key] || 1, label, 1);
      input.dataset.docField = key;
      input.max = '1000';
      parPanel.fields.append(input);
    }
    parPanel.fields.append(applyButton('pixel_aspect_ratio', 'Apply Aspect Ratio', 'Apply pixel aspect ratio via /api/document/edit'));
    section.body.append(parPanel.panel);

    const color = editState.color || {};
    const colorPanel = editPanel('color', 'Color Values');
    const colorSelects = [
      ['primaries', 'Color primaries', [['', '(probe / unchanged)'], ...Object.entries(COLOR_LABELS.primaries)]],
      ['matrix', 'Matrix coefficients', [['', '(probe / unchanged)'], ...Object.entries(COLOR_LABELS.matrix)]],
      ['transfer', 'Transfer characteristics', [['', '(probe / unchanged)'], ...Object.entries(COLOR_LABELS.transfer)]],
      ['range', 'Range', [['', '(probe / unchanged)'], ...Object.entries(COLOR_LABELS.range)]],
    ];
    for (const [key, label, options] of colorSelects) {
      const select = selectField(label, options, color[key] || '');
      select.dataset.docField = key;
      colorPanel.fields.append(select);
    }
    colorPanel.fields.append(applyButton('color', 'Apply Color', 'Apply colour primaries/matrix/transfer/range via /api/document/edit'));
    section.body.append(colorPanel.panel);

    const langPanel = editPanel('video-language', 'Video Language');
    const langInput = textField(editState.video_language || '', 'Video language', 'e.g. eng');
    langInput.dataset.docField = 'language';
    langInput.maxLength = 32;
    langPanel.fields.append(langInput, applyButton('video_language', 'Apply Language', 'Apply video language via /api/document/edit'));
    section.body.append(langPanel.panel);

    const ov = editState.export_overrides && typeof editState.export_overrides === 'object' ? editState.export_overrides : {};
    const ovPanel = editPanel('export-overrides', 'Export Overrides (session — probe values stay read-only)');
    const ovSelects = [
      ['codec', 'Export video codec', [['', '(no override)'], ['h264', 'H.264 (libx264)'], ['hevc', 'HEVC (libx265)'], ['av1', 'AV1 (libsvtav1)'], ['vp9', 'VP9 (libvpx-vp9)'], ['copy', 'Copy']] , ov.codec || ''],
      ['bit_depth', 'Export bit depth', [['', '(probe / no override)'], ['8', '8-bit'], ['10', '10-bit']], isFiniteNumber(ov.bit_depth) ? String(ov.bit_depth) : ''],
      ['chroma_subsampling', 'Export chroma subsampling', [['', '(probe / no override)'], ['4:2:0', '4:2:0'], ['4:2:2', '4:2:2'], ['4:4:4', '4:4:4']], ov.chroma_subsampling || ''],
      ['alpha_channel', 'Export alpha channel', [['', '(probe / no override)'], ['false', 'Disabled'], ['true', 'Enabled']], typeof ov.alpha_channel === 'boolean' ? String(ov.alpha_channel) : ''],
      ['container', 'Export container override', [['', '(from output extension)'], ['mp4', 'MP4'], ['mov', 'MOV'], ['m4v', 'M4V'], ['mkv', 'Matroska MKV'], ['ts', 'MPEG-TS'], ['m2ts', 'M2TS'], ['webm', 'WebM']], ov.container || ''],
      ['audio_codec', 'Export audio codec override', [['', '(preset / no override)'], ['aac', 'AAC'], ['opus', 'Opus (libopus)'], ['mp3', 'MP3 (libmp3lame)'], ['flac', 'FLAC'], ['pcm_s16le', 'PCM 16-bit'], ['pcm_s24le', 'PCM 24-bit'], ['ac3', 'AC-3'], ['copy', 'Copy']], ov.audio_codec || ''],
    ];
    for (const [key, label, options, value] of ovSelects) {
      const select = selectField(label, options, value);
      select.dataset.docField = key;
      ovPanel.fields.append(select);
    }
    const bitrateInput = textField(ov.bitrate || '', 'Export video bitrate (e.g. 8M, 5000k)', 'e.g. 8M');
    bitrateInput.dataset.docField = 'bitrate';
    bitrateInput.maxLength = 16;
    const bitDepthInputAlready = ovPanel.fields.querySelector('[data-doc-field="bit_depth"]');
    if (bitDepthInputAlready) bitDepthInputAlready.dataset.docField = 'bit_depth';
    const fpsInput = textField(isFiniteNumber(ov.frame_rate) ? String(ov.frame_rate) : '', 'Export frame rate override (fps, 1-240)', 'e.g. 30');
    fpsInput.type = 'number';
    fpsInput.min = '1';
    fpsInput.max = '240';
    fpsInput.step = '0.001';
    fpsInput.dataset.docField = 'frame_rate';
    const durInput = textField(isFiniteNumber(ov.duration_ms) ? String(ov.duration_ms / 1000) : '', 'Export duration override (seconds)', 'e.g. 10');
    durInput.type = 'number';
    durInput.min = '0.001';
    durInput.max = '86400';
    durInput.step = '0.001';
    durInput.dataset.docField = 'duration_s';
    const audioBitrateInput = textField(ov.audio_bitrate || '', 'Export audio bitrate (e.g. 128k, 192k)', 'e.g. 128k');
    audioBitrateInput.dataset.docField = 'audio_bitrate';
    audioBitrateInput.maxLength = 16;
    const scaleInput = textField(ov.scale || '', 'Export video scale override (e.g. 1/2, 50%, 0.5)', 'e.g. 1/2');
    scaleInput.dataset.docField = 'scale';
    scaleInput.maxLength = 16;
    ovPanel.fields.append(bitrateInput, fpsInput, durInput, audioBitrateInput, scaleInput,
      applyButton('export_overrides', 'Apply Export Overrides', 'Apply session export overrides via /api/document/edit'),
      applyButton('export_overrides_clear', 'Clear Overrides', 'Clear all session export overrides'));
    section.body.append(ovPanel.panel);

    const resetRow = el('div', 'insp-btn-row');
    resetRow.append(applyButton('reset', 'Reset Session Edits', 'Clear all session document edits (clean aperture, PAR, colour, audio, subtitle, trim, chapters, flags, metadata)'));
    section.body.append(resetRow);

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
    const isEdit = view.inspectorMode === 'edit';
    const rows = [];
    for (let i = 0; i < count; i += 1) {
      const track = audioTrackInfo(doc, i);
      const trackChannels = channelsLabel(audioTrackNumber(track, 'channels', 'channels', doc));
      const trackFormat = audioTrackFormat(doc, track);
      const ae = audioEdit(i);
      const lang = ae.language || (track && typeof track.language === 'string' && track.language ? track.language : null);
      const mute = el('input');
      mute.type = 'checkbox';
      mute.dataset.audioMute = String(i);
      mute.disabled = !isEdit;
      mute.checked = !!ae.mute;
      mute.title = isEdit
        ? 'Session mute state for this track — sends /api/document/edit (audio.mute)'
        : 'Read-only in Inspect mode — switch to Edit to change mute';
      mute.setAttribute('aria-label', `Mute audio track ${i + 1}`);
      const solo = el('input');
      solo.type = 'checkbox';
      solo.dataset.audioSolo = String(i);
      solo.disabled = !isEdit;
      solo.checked = !!ae.solo;
      solo.title = isEdit
        ? 'Session solo state for this track — sends /api/document/edit (audio.solo)'
        : 'Read-only in Inspect mode — switch to Edit to change solo';
      solo.setAttribute('aria-label', `Solo audio track ${i + 1}`);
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
          lang,
          el('span', 'avail', playable ? 'Ready' : 'Not decoded'),
          mute,
          solo,
        ],
      });
    }
    section.body.append(buildTable(
      'AudioTrackTable',
      ['Track', 'Name', 'File', 'Channels', 'Format', 'Language', 'Availability', 'Mute', 'Solo'],
      rows,
    ));
    section.body.append(el('p', 'insp-note', isEdit
      ? 'Mute and Solo checkboxes and the Language editor below send session edits to /api/document/edit. Both states are stored in the GUI session document.'
      : 'Mute and Solo checkboxes are read-only in Inspect mode; switch to Edit to change them.'));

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
    const selectedEdit = audioEdit(view.selectedAudio);
    const selectedLang = selectedEdit.language || (selectedTrack && typeof selectedTrack.language === 'string' && selectedTrack.language ? selectedTrack.language : null);
    details.append(
      inspRow('Program', labels[view.selectedAudio] || `Audio ${view.selectedAudio + 1}`, { editable: true }),
      inspRow('Format', selFormat, { editable: true }),
      inspRow('Channels', channelsText, { editable: true }),
      inspRow('Bit Depth', bitDepth, { editable: true }),
      inspRow('Bit Rate', bitRate, { editable: true }),
      inspRow('Sample Rate', sampleRate, { editable: true }),
      inspRow('Language', selectedLang, { live: true }),
      inspRow('Duration', isFiniteNumber(est) ? formatDuration(est) : null, { editable: true }),
    );
    if (isEdit) {
      const panel = editPanel('audio-language', `Audio Session Language · Track ${view.selectedAudio + 1}`);
      const input = textField(selectedEdit.language || '', 'Audio language', 'e.g. eng');
      input.dataset.docField = 'language';
      input.maxLength = 32;
      const apply = applyButton('audio_language', 'Apply Language', `Apply language for audio track ${view.selectedAudio + 1} via /api/document/edit`);
      apply.dataset.audioIndex = String(view.selectedAudio);
      panel.fields.append(input, apply);
      details.append(panel.panel);
    }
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

      const subEdit = subtitleEdit();
      const details = el('div', 'insp-details');
      details.dataset.panel = 'SubtitleDetails';
      details.append(el('h5', 'subhead', 'SubtitleDetails'));
      details.append(
        inspRow('Format', formatText, { editable: true }),
        inspRow('Encoding', subEdit.encoding || null, { live: true }),
        inspRow('Language', subEdit.language || null, { live: true }),
        inspRow('Timecode Format', subEdit.timecode_format || null, { live: true }),
        inspRow('Start', subEdit.start_timecode || null, { live: true }),
        inspRow('Duration', isFiniteNumber(est) ? formatDuration(est) : null, { editable: true }),
      );
      if (view.inspectorMode === 'edit') {
        const panel = editPanel('subtitles', 'Subtitle Edits');
        const specs = [
          ['language', 'Subtitle language', subEdit.language || '', 'e.g. eng', 32],
          ['encoding', 'Subtitle encoding', subEdit.encoding || '', 'e.g. UTF-8', 32],
          ['timecode_format', 'Timecode format', subEdit.timecode_format || '', 'e.g. 30 fps NDF', 32],
          ['start_timecode', 'Start timecode', subEdit.start_timecode || '', '00:00:00:00', 16],
        ];
        for (const [key, label, value, placeholder, max] of specs) {
          const input = textField(value, label, placeholder);
          input.dataset.docField = key;
          input.maxLength = max;
          panel.fields.append(input);
        }
        panel.fields.append(applyButton('subtitle', 'Apply Subtitles', 'Apply subtitle language, encoding, timecode format and start timecode via /api/document/edit'));
        details.append(panel.panel);
      }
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
    const liveNow = currentMediaTime();
    const isEdit = view.inspectorMode === 'edit';
    const edits = currentEdits();
    const subEdit = subtitleEdit();
    const startTc = subEdit.start_timecode || '00:00:00:00';
    const timecode = inspSection('Timecode', { actions: [] });
    const startCell = valueNode(startTc, { label: 'Starting timecode', editable: true, live: true });
    timecode.body.append(buildTable(
      'TimecodeTable',
      ['Source', 'Starting Timecode', 'Current (player)'],
      [['Document timeline', startCell, liveNow === null ? '—' : formatTimecode(liveNow, fpsRate())]],
    ));
    timecode.body.append(el('p', 'insp-note', `Estimated duration: ${isFiniteNumber(est) ? formatDuration(est) : '—'}. Frame rate: ${exactFps ? fpsLabel(doc) : `${DEFAULT_FPS} fps assumed for stepping`}. The native probes do not report a timecode track; the starting timecode is the document origin or the Subtitle Edits start timecode.`));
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
    const trimEdit = edits.trim && typeof edits.trim === 'object' ? edits.trim : {};
    const trimInMs = isFiniteNumber(trimEdit.in_ms) ? trimEdit.in_ms : null;
    const trimOutMs = isFiniteNumber(trimEdit.out_ms) ? trimEdit.out_ms : null;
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
    trim.body.append(
      inspRow('Session Trim In', isFiniteNumber(trimInMs) ? formatDuration(trimInMs) : null, { live: true }),
      inspRow('Session Trim Out', isFiniteNumber(trimOutMs) ? formatDuration(trimOutMs) : null, { live: true }),
    );
    if (isEdit) {
      const panel = editPanel('trim', 'Trim Edits (seconds)');
      const inInput = textField(isFiniteNumber(trimInMs) ? String(trimInMs / 1000) : '', 'Trim In (seconds)', '0');
      inInput.type = 'number';
      inInput.min = '0';
      inInput.step = '0.001';
      inInput.dataset.docField = 'in_ms';
      const outInput = textField(isFiniteNumber(trimOutMs) ? String(trimOutMs / 1000) : '', 'Trim Out (seconds)', 'duration');
      outInput.type = 'number';
      outInput.min = '0';
      outInput.step = '0.001';
      outInput.dataset.docField = 'out_ms';
      const clearTrim = applyButton('trim-clear', 'Clear Trim', 'Clear the session trim In/Out');
      panel.fields.append(inInput, outInput, applyButton('trim', 'Apply Trim', 'Apply session trim In/Out via /api/document/edit'), clearTrim);
      trim.body.append(panel.panel);
    }
    trim.body.append(el('p', 'insp-note', 'Marks use the current player time and can be copied into the Export form trim fields. Session trim values are stored in the GUI session document.'));
    body.append(trim.root);

    const chapters = inspSection('Chapters', { actions: [] });
    const chapterList = Array.isArray(edits.chapters) ? edits.chapters : [];
    const chapterRows = chapterList.map((chapter, i) => {
      const go = el('button', 'btn btn-ghost btn-xs', 'Go');
      go.type = 'button';
      go.dataset.chapterGo = String(i);
      go.title = `Seek to chapter "${chapter.title || i + 1}"`;
      const cells = [
        chapter.title || `Chapter ${i + 1}`,
        formatTimecode((isFiniteNumber(chapter.start_ms) ? chapter.start_ms : 0) / 1000, fpsRate()),
        go,
      ];
      if (isEdit) {
        const wrap = el('span', 'row-actions');
        const edit = el('button', 'row-btn', 'Edit');
        edit.type = 'button';
        edit.dataset.chapterEdit = String(i);
        edit.title = `Edit chapter "${chapter.title || i + 1}"`;
        const remove = el('button', 'row-btn is-danger', 'Remove');
        remove.type = 'button';
        remove.dataset.chapterRemove = String(i);
        remove.title = `Remove chapter "${chapter.title || i + 1}"`;
        wrap.append(edit, remove);
        cells.push(wrap);
      }
      return cells;
    });
    chapters.body.append(buildTable(
      'ChaptersTable',
      isEdit ? ['Title', 'Time', 'Go', 'Edit'] : ['Title', 'Time', 'Go'],
      chapterRows,
      { empty: 'No chapters reported.' },
    ));
    if (isEdit) {
      const panel = editPanel('chapter', view.chapterEdit !== null && view.chapterEdit !== undefined ? `Edit Chapter ${view.chapterEdit + 1}` : 'Add Chapter');
      const titleInput = textField('', 'Chapter title', 'Chapter title');
      titleInput.id = 'chapter-title';
      titleInput.maxLength = 120;
      const startInput = textField('', 'Chapter start (seconds)', '0');
      startInput.id = 'chapter-start';
      startInput.type = 'number';
      startInput.min = '0';
      startInput.step = '0.001';
      const editing = view.chapterEdit !== null && view.chapterEdit !== undefined;
      if (editing && chapterList[view.chapterEdit]) {
        titleInput.value = chapterList[view.chapterEdit].title || '';
        startInput.value = String((chapterList[view.chapterEdit].start_ms || 0) / 1000);
      }
      panel.fields.append(titleInput, startInput, applyButton(editing ? 'chapter-update' : 'chapter-add', editing ? 'Update Chapter' : 'Add Chapter', editing ? 'Update chapter via /api/document/edit' : 'Add chapter via /api/document/edit'));
      if (editing) {
        const cancel = el('button', 'btn btn-ghost btn-xs', 'Cancel Edit');
        cancel.type = 'button';
        cancel.dataset.chapterCancel = '1';
        panel.fields.append(cancel);
      }
      chapters.body.append(panel.panel);
    }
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
    flags.body.append(el('p', 'insp-note', 'Engine session flags read from /api/state. Per-frame media flags are not reported by the native probes; document flags added below are session edits.'));
    body.append(flags.root);

    const isEdit = view.inspectorMode === 'edit';
    const flagList = Array.isArray(currentEdits().flags) ? currentEdits().flags : [];
    const addSection = inspSection('Document Flags', { actions: [] });
    const docRows = flagList.map((flag, i) => {
      const go = el('button', 'btn btn-ghost btn-xs', 'Go');
      go.type = 'button';
      go.dataset.flagGo = String(i);
      go.title = `Seek to flag "${flag.title || i + 1}"`;
      const cells = [
        flag.title || `Flag ${i + 1}`,
        flag.details || '—',
        formatDuration(isFiniteNumber(flag.start_ms) ? flag.start_ms : 0),
        formatDuration(isFiniteNumber(flag.end_ms) ? flag.end_ms : 0),
        flag.level || 'info',
        go,
      ];
      if (isEdit) {
        const wrap = el('span', 'row-actions');
        const edit = el('button', 'row-btn', 'Edit');
        edit.type = 'button';
        edit.dataset.flagEdit = String(i);
        edit.title = `Edit flag "${flag.title || i + 1}"`;
        const remove = el('button', 'row-btn is-danger', 'Remove');
        remove.type = 'button';
        remove.dataset.flagRemove = String(i);
        remove.title = `Remove flag "${flag.title || i + 1}"`;
        wrap.append(edit, remove);
        cells.push(wrap);
      }
      return cells;
    });
    addSection.body.append(buildTable(
      'DocumentFlagsTable',
      isEdit ? ['Title', 'Details', 'Start', 'End', 'Level', 'Go', 'Edit'] : ['Title', 'Details', 'Start', 'End', 'Level', 'Go'],
      docRows,
      { empty: 'No document flags reported.' },
    ));
    if (isEdit) {
      const editing = view.flagEdit !== null && view.flagEdit !== undefined;
      const panel = editPanel('flag', editing ? `Edit Flag ${view.flagEdit + 1}` : 'Add Flag');
      const titleInput = textField('', 'Flag title', 'Flag title');
      titleInput.id = 'flag-title';
      titleInput.maxLength = 120;
      const detailsInput = el('textarea');
      detailsInput.id = 'flag-details';
      detailsInput.rows = 2;
      detailsInput.maxLength = 240;
      detailsInput.placeholder = 'Details (optional)';
      detailsInput.setAttribute('aria-label', 'Flag details');
      const startInput = textField('', 'Flag start (seconds)', '0');
      startInput.id = 'flag-start';
      startInput.type = 'number';
      startInput.min = '0';
      startInput.step = '0.001';
      const endInput = textField('', 'Flag end (seconds)', '0');
      endInput.id = 'flag-end';
      endInput.type = 'number';
      endInput.min = '0';
      endInput.step = '0.001';
      const levelSelect = selectField('Flag level', [['info', 'Info'], ['warning', 'Warning'], ['error', 'Error']], 'info');
      levelSelect.id = 'flag-level';
      if (editing && flagList[view.flagEdit]) {
        const cur = flagList[view.flagEdit];
        titleInput.value = cur.title || '';
        detailsInput.value = cur.details || '';
        startInput.value = String((cur.start_ms || 0) / 1000);
        endInput.value = String((cur.end_ms || 0) / 1000);
        levelSelect.value = cur.level || 'info';
      }
      panel.fields.append(titleInput, detailsInput, startInput, endInput, levelSelect,
        applyButton(editing ? 'flag-update' : 'flag-add', editing ? 'Update Flag' : 'Add Flag', editing ? 'Update flag via /api/document/edit' : 'Add flag via /api/document/edit'));
      if (editing) {
        const cancel = el('button', 'btn btn-ghost btn-xs', 'Cancel Edit');
        cancel.type = 'button';
        cancel.dataset.flagCancel = '1';
        panel.fields.append(cancel);
      }
      addSection.body.append(panel.panel);
    }
    body.append(addSection.root);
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
    const base = `/api/media?path=${encodeURIComponent(path)}`;
    const scale = frameScaleSpec();
    return scale ? `${base}&scale=${scale.text}` : base;
  }

  function frameScaleSpec() {
    const pct = DECODE_SCALES.includes(Number(view.prefs.decodeScale)) ? Number(view.prefs.decodeScale) : 100;
    let num = pct;
    let den = view.prefs.reducedScale ? 200 : 100;
    const gcd = (a, b) => (b === 0 ? a : gcd(b, a % b));
    const g = gcd(num, den) || 1;
    num = Math.round(num / g);
    den = Math.round(den / g);
    if (num >= den) return null;
    return { num, den, text: `${num}/${den}` };
  }

  function frameUrl(path, t) {
    const secs = isFiniteNumber(t) && t > 0 ? t : 0;
    const base = `/api/frame?path=${encodeURIComponent(path)}&t=${secs.toFixed(3)}`;
    const scale = frameScaleSpec();
    return scale ? `${base}&scale=${scale.text}` : base;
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
      // The DRC gain stage sits between the analyser and the destination so the
      // Preferences ▸ Audio cut/boost/mode trim only affects the audible output.
      const drcGain = ctx.createGain();
      drcGain.gain.value = 1;
      source.connect(analyserMono);
      analyserMono.connect(drcGain);
      drcGain.connect(ctx.destination);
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
        ctx, source, splitter, analyserL, analyserR, analyserMono, drcGain,
        bufL: new Float32Array(analyserL.fftSize),
        bufR: new Float32Array(analyserR.fftSize),
        bufMono: new Float32Array(analyserMono.fftSize),
      };
      applyAudioPrefs();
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
    const scaleKey = frameScaleSpec() ? frameScaleSpec().text : '1/1';
    view.mediaKey = `${path}|${doc.format || ''}|${doc.kind || ''}|${scaleKey}`;
    view.mediaMeta = { width: 0, height: 0, duration: 0, ready: false };
    teardownAudioGraph();

    const wireMedia = (element, mediaKind) => {
      let scaleRetried = false;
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
        // If the scaled preview proxy fails (e.g. FFmpeg unavailable), retry once
        // with the original media before falling back to a still frame.
        if (!scaleRetried && frameScaleSpec() && String(element.src || '').includes('scale=')) {
          scaleRetried = true;
          element.src = `/api/media?path=${encodeURIComponent(path)}`;
          try { element.load(); } catch (_) { /* ignore */ }
          return;
        }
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
    const key = `${doc.path}|${doc.format || ''}|${doc.kind || ''}|${frameScaleSpec() ? frameScaleSpec().text : '1/1'}`;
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

  function overrideMuxer(container) {
    return {
      mp4: 'mp4', m4v: 'mp4', mov: 'mov', mkv: 'matroska', ts: 'mpegts', m2ts: 'mpegts', webm: 'webm',
    }[container] || null;
  }

  function overridePixelFormat(ov) {
    if (!ov || typeof ov !== 'object') return null;
    if (typeof ov.pixel_format === 'string' && ov.pixel_format) return ov.pixel_format;
    if (!ov.chroma_subsampling && !isFiniteNumber(ov.bit_depth) && typeof ov.alpha_channel !== 'boolean') return null;
    let base = 'yuv420p';
    if (ov.chroma_subsampling === '4:2:2') base = 'yuv422p';
    else if (ov.chroma_subsampling === '4:4:4') base = 'yuv444p';
    if (ov.alpha_channel === true) return base.replace('yuv', 'yuva');
    if (ov.bit_depth === 10) return `${base}10le`;
    return base;
  }

  function parseScaleFactor(raw) {
    const s = String(raw === null || raw === undefined ? '' : raw).trim();
    if (!s) return null;
    if (s.includes('/')) {
      const [a, b] = s.split('/').map((p) => Number(p.trim()));
      if (!Number.isFinite(a) || !Number.isFinite(b) || a <= 0 || b <= 0 || a > b) return null;
      return a / b;
    }
    if (s.endsWith('%')) {
      const n = Number(s.slice(0, -1).trim());
      if (!Number.isFinite(n) || n <= 0 || n > 100) return null;
      return n / 100;
    }
    const n = Number(s);
    if (!Number.isFinite(n) || n <= 0) return null;
    if (n <= 1) return n;
    if (n <= 100) return n / 100;
    return null;
  }

  function overrideAudioEncoder(codec) {
    return {
      aac: 'aac',
      opus: 'libopus',
      mp3: 'libmp3lame',
      flac: 'flac',
      pcm_s16le: 'pcm_s16le',
      pcm_s24le: 'pcm_s24le',
      ac3: 'ac3',
      copy: 'copy',
    }[codec] || null;
  }

  function overrideCompatibilityError(ov, preset) {
    if (!ov || typeof ov !== 'object') return null;
    if (ov.container === 'webm' && (ov.codec === 'h264' || ov.codec === 'hevc')) {
      return `codec override '${ov.codec}' cannot be muxed into WebM; choose codec vp9 or av1, or use container mp4/mkv/ts.`;
    }
    if (ov.audio_codec === 'copy' && typeof ov.audio_bitrate === 'string' && ov.audio_bitrate) {
      return 'audio bitrate override cannot be used with audio codec copy; choose an audio encoder (aac, opus, mp3, flac, pcm) or remove the bitrate.';
    }
    const derived = overridePixelFormat(ov);
    if (ov.codec === 'copy' && (derived || isFiniteNumber(ov.bit_depth) || ov.chroma_subsampling || typeof ov.alpha_channel === 'boolean')) {
      return 'pixel format / bit depth / chroma / alpha overrides cannot be applied with codec=copy; choose codec h264, hevc, av1 or vp9.';
    }
    if (!ov.codec && preset === 'copy' && derived) {
      return 'pixel format / bit depth / chroma / alpha overrides cannot be applied to a stream-copied video track; choose a codec override (h264, hevc, av1 or vp9) or remove the pixel override.';
    }
    if (!ov.codec && preset === 'copy' && typeof ov.audio_bitrate === 'string' && ov.audio_bitrate && !ov.audio_codec) {
      return 'audio bitrate override needs an audio codec override when exporting with the copy preset.';
    }
    if (preset === 'copy' && !ov.codec && (isFiniteNumber(ov.frame_rate) || (typeof ov.scale === 'string' && ov.scale))) {
      return 'frame rate / scale overrides need a codec override or an encoding preset when video is stream-copied.';
    }
    if (ov.codec && derived) {
      const tenBit = derived.includes('10le') || derived.includes('12le');
      const alpha = derived.startsWith('yuva');
      if (ov.codec === 'h264' && (tenBit || alpha)) {
        return `H.264 (libx264) cannot encode pixel format '${derived}': libx264 is 8-bit without alpha. For 10-bit choose codec hevc or av1; for alpha choose codec vp9 with container webm; or set bit depth 8 / alpha off.`;
      }
      if (ov.codec === 'hevc' && alpha) {
        return `HEVC (libx265) does not support pixel format '${derived}' with alpha; choose codec vp9 with container webm for alpha, or turn alpha off.`;
      }
      if (ov.codec === 'av1' && alpha) {
        return `AV1 (libsvtav1) does not support pixel format '${derived}' with alpha; choose codec vp9 with container webm for alpha, or turn alpha off.`;
      }
      if (ov.codec === 'vp9' && tenBit) {
        return `VP9 10-bit pixel format '${derived}' requires a high-bit-depth libvpx-vp9 profile; choose codec hevc or av1 for 10-bit, or set bit depth to 8.`;
      }
      if (ov.codec === 'vp9' && alpha && ov.container && ov.container !== 'webm' && ov.container !== 'mkv') {
        return 'alpha VP9 (yuva420p) requires container webm or mkv; change the container override or turn alpha off.';
      }
    }
    return null;
  }

  function stripCpuVideoEncodeArgs(args) {
    const dropWithValue = new Set(['-c:v', '-vcodec', '-codec:v', '-preset', '-crf', '-b:v', '-maxrate', '-bufsize', '-tune', '-profile:v']);
    const out = [];
    for (let i = 0; i < args.length; i += 1) {
      const token = args[i];
      if (dropWithValue.has(token)) {
        i += 1;
        continue;
      }
      out.push(token);
    }
    return out;
  }

  function exportOutputExt(preset, sourcePath) {
    const ov = currentOverrides();
    if (typeof ov.container === 'string' && ov.container) return ov.container;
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
    const ov = currentOverrides();
    const ovCodec = typeof ov.codec === 'string' && ov.codec ? ov.codec : null;
    const hasExplicitStart = args.length > 0;
    if (ovCodec) {
      if (ovCodec === 'copy') {
        args.push('-c:v', 'copy');
      } else if (ovCodec === 'h264') {
        args.push('-c:v', 'libx264', '-preset', 'medium');
      } else if (ovCodec === 'hevc') {
        args.push('-c:v', 'libx265', '-preset', 'medium');
      } else if (ovCodec === 'av1') {
        args.push('-c:v', 'libsvtav1', '-preset', '8');
      } else if (ovCodec === 'vp9') {
        args.push('-c:v', 'libvpx-vp9', '-b:v', '0', '-crf', '32');
      }
      if (preset === 'mp4-h264-aac') args.push('-c:a', 'aac', '-b:a', '192k');
      else if (preset === 'webm-vp9-opus') args.push('-c:a', 'libopus', '-b:a', '128k');
      else if (ovCodec === 'vp9' || ov.container === 'webm') args.push('-c:a', 'libopus', '-b:a', '128k');
      else if (ovCodec !== 'copy') args.push('-c:a', 'aac', '-b:a', '128k');
      else args.push('-c:a', 'aac', '-b:a', '128k');
    } else if (preset === 'mp4-h264-aac') {
      args.push('-c:v', 'libx264', '-preset', 'medium', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-b:a', '192k', '-movflags', '+faststart');
    } else if (preset === 'webm-vp9-opus') {
      args.push('-c:v', 'libvpx-vp9', '-b:v', '0', '-crf', '32', '-c:a', 'libopus', '-b:a', '128k');
    } else {
      args.push('-map', '0', '-c', 'copy');
    }
    const pix = overridePixelFormat(ov);
    if (pix) args.push('-pix_fmt', pix);
    if (typeof ov.bitrate === 'string' && ov.bitrate) args.push('-b:v', ov.bitrate);
    if (isFiniteNumber(ov.frame_rate)) args.push('-r', String(ov.frame_rate));
    const hasDurationArg = args.some((token) => token === '-t' || token === '-to');
    if (isFiniteNumber(ov.duration_ms) && ov.duration_ms > 0 && !isFiniteNumber(end)) {
      args.push('-t', String(ov.duration_ms / 1000));
    } else if (hasExplicitStart && !hasDurationArg && isFiniteNumber(ov.duration_ms) && ov.duration_ms > 0 && isFiniteNumber(start) && start > 0) {
      // A session duration override bounds the export when only a start is set.
    }
    if (typeof ov.container === 'string' && ov.container) {
      const muxer = overrideMuxer(ov.container);
      if (muxer) args.push('-f', muxer);
    }
    if (typeof ov.scale === 'string' && ov.scale.trim()) {
      const factor = parseScaleFactor(ov.scale);
      if (factor !== null && factor < 1) {
        args.push('-vf', `scale=trunc(iw*${factor}/2)*2:trunc(ih*${factor}/2)*2`);
      }
    }
    if (typeof ov.audio_codec === 'string' && ov.audio_codec) {
      const enc = overrideAudioEncoder(ov.audio_codec);
      if (enc) args.push('-c:a', enc);
    }
    if (typeof ov.audio_bitrate === 'string' && ov.audio_bitrate) {
      args.push('-b:a', ov.audio_bitrate);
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

  function exportPresetCodecText(preset) {
    return {
      copy: 'stream copy (no re-encode)',
      'mp4-h264-aac': 'libx264 + aac',
      'webm-vp9-opus': 'libvpx-vp9 + libopus',
    }[preset] || preset;
  }

  function exportFormState() {
    const doc = view.doc;
    if (!doc) return { ok: false, error: 'Open a document before exporting.' };
    if (view.exportBusy) return { ok: false, error: 'An export is already running.' };
    const input = doc.path;
    const output = $('export-output').value.trim();
    const preset = $('export-preset').value;
    if (!output) return { ok: false, error: 'Enter an output path.', focus: 'export-output' };
    if (output.toLowerCase() === input.toLowerCase()) {
      return { ok: false, error: 'Output path must differ from the input file.' };
    }
    const compat = overrideCompatibilityError(currentOverrides(), preset);
    if (compat) return { ok: false, error: compat };
    const startRes = readOptionalSeconds('export-start');
    if (startRes.error) return { ok: false, error: startRes.error };
    const endRes = readOptionalSeconds('export-end');
    if (endRes.error) return { ok: false, error: endRes.error };
    if (isFiniteNumber(startRes.value) && isFiniteNumber(endRes.value) && endRes.value <= startRes.value) {
      return { ok: false, error: 'End must be greater than Start.' };
    }
    const args = buildExportArgs(preset, startRes.value, endRes.value);
    return { ok: true, doc, input, output, preset, start: startRes.value, end: endRes.value, args };
  }

  function exportSummaryLines(doc, state) {
    const preset = state && state.preset ? state.preset : ($('export-preset') ? $('export-preset').value : view.prefs.exportPreset);
    const targetExt = (state && state.output ? extOf(state.output) : exportOutputExt(preset, doc ? doc.path : '')).toUpperCase() || '—';
    const container = doc
      ? `${doc.format || 'media'}${doc['major brand'] ? ` · ${doc['major brand']}` : ''} → ${targetExt} · ${exportPresetLabel(preset)}`
      : '—';
    const vc = doc ? trackCount('video') : null;
    const vcodec = doc ? (codecList('video codecs')[0] || doc.videoCodec || null) : null;
    const ov = currentOverrides();
    const ovBits = [];
    if (typeof ov.codec === 'string' && ov.codec) ovBits.push(`codec ${ov.codec}`);
    if (typeof ov.bitrate === 'string' && ov.bitrate) ovBits.push(`bitrate ${ov.bitrate}`);
    if (isFiniteNumber(ov.frame_rate)) ovBits.push(`${ov.frame_rate} fps`);
    const ovPix = overridePixelFormat(ov);
    if (ovPix) ovBits.push(ovPix);
    if (isFiniteNumber(ov.bit_depth)) ovBits.push(`${ov.bit_depth}-bit`);
    if (typeof ov.chroma_subsampling === 'string' && ov.chroma_subsampling) ovBits.push(`chroma ${ov.chroma_subsampling}`);
    if (ov.alpha_channel === true) ovBits.push('alpha');
    if (isFiniteNumber(ov.duration_ms)) ovBits.push(`duration ${formatDuration(ov.duration_ms)}`);
    if (typeof ov.scale === 'string' && ov.scale) ovBits.push(`scale ${ov.scale}`);
    if (typeof ov.audio_codec === 'string' && ov.audio_codec) ovBits.push(`audio codec ${ov.audio_codec}`);
    if (typeof ov.audio_bitrate === 'string' && ov.audio_bitrate) ovBits.push(`audio bitrate ${ov.audio_bitrate}`);
    const ovSuffix = ovBits.length ? ` · session overrides: ${ovBits.join(', ')}` : '';
    const video = doc
      ? `${vc ? `${vc} track(s)${vcodec ? ` · ${vcodec}` : ''} → ${exportPresetCodecText(preset)}` : 'No Video'}${ovSuffix}`
      : '—';
    const ac = doc ? trackCount('audio') : null;
    const acodec = doc ? (codecList('audio codecs')[0] || (doc.format === 'WAV' ? 'PCM' : null)) : null;
    const audio = doc
      ? (ac ? `${ac} track(s)${acodec ? ` · ${acodec}` : ''} → ${preset === 'copy' ? 'stream copy' : 'aac / libopus'}` : 'No Audio')
      : '—';
    const sub = (doc && trackCount('subtitle')) ? trackCount('subtitle') : 0;
    const start = state && isFiniteNumber(state.start) ? state.start : 0;
    const end = state && isFiniteNumber(state.end) ? state.end : null;
    const startTc = (currentEdits().subtitle && currentEdits().subtitle.start_timecode) || '00:00:00:00';
    const timecode = doc
      ? `${startTc} · start ${start > 0 ? `${start}s` : '0s (beginning)'}${end !== null ? ` · end ${end}s` : ' · end (full duration)'}${sub ? ` · ${sub} subtitle track(s)` : ''}`
      : '—';
    const findings = view.analysis && Array.isArray(view.analysis.findings)
      ? view.analysis.findings.filter((f) => f && (f.severity === 'error' || f.severity === 'warning')).length : 0;
    const restrictions = doc
      ? `No container restrictions reported by probes${findings ? ` · ${findings} analysis warning(s)/error(s)` : ''}`
      : 'No document';
    return [
      ['container', 'Container:', container],
      ['video', 'Video:', video],
      ['audio', 'Audio:', audio],
      ['timecode', 'Timecode:', timecode],
      ['restrictions', 'Restrictions:', restrictions],
    ];
  }

  function renderExportRows() {
    const box = $('export-rows');
    if (!box) return;
    box.replaceChildren();
    const lines = exportSummaryLines(view.doc, view.doc ? {
      preset: $('export-preset') ? $('export-preset').value : view.prefs.exportPreset,
      start: readOptionalSeconds('export-start').value,
      end: readOptionalSeconds('export-end').value,
    } : null);
    for (const [, label, value] of lines) {
      const row = el('div', 'export-row');
      row.append(el('span', 'export-label', label), el('span', 'export-value', value));
      box.append(row);
    }
  }

  function exportJobStateLabel(job) {
    if (job.status === 'running') return 'Running…';
    if (job.status === 'ok') return 'Done';
    if (job.status === 'cancelled') return 'Cancelled';
    return 'Error';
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
    } else {
      for (const job of jobs) {
        const row = el('div', `export-job is-${job.status}`);
        const head = el('div', 'export-job-head');
        head.append(
          el('span', 'export-job-title', `Job #${job.id} · ${exportPresetLabel(job.preset)}`),
          el('span', 'export-job-state', exportJobStateLabel(job)),
        );
        const out = el('div', 'export-job-path', `→ ${job.output}`);
        const detail = el('div', 'export-job-detail');
        if (job.status === 'running') detail.textContent = `ffmpeg ${job.args.join(' ')}`;
        else if (job.status === 'ok') detail.textContent = isFiniteNumber(job.size) ? `Saved ${formatBytes(job.size)} (${job.size} bytes)` : 'Saved (size unavailable)';
        else detail.textContent = job.error || (job.status === 'cancelled' ? 'Cancelled' : 'Export failed');
        row.append(head, out, detail);
        box.append(row);
      }
    }
    renderExportProgress();
  }

  function renderExportProgress() {
    const list = $('export-progress-list');
    if (!list) return;
    list.replaceChildren();
    const jobs = view.exportJobs;
    if (!jobs.length) {
      list.append(el('div', 'export-progress-empty', 'No export jobs. Confirm an export from Export Details to start one.'));
      return;
    }
    for (const job of jobs) {
      const row = el('div', `export-progress-row is-${job.status}`);
      const hasProgress = job.status === 'running' && isFiniteNumber(job.progress);
      if (hasProgress) row.classList.add('has-progress');
      const head = el('div', 'export-progress-head');
      const title = job.serverId !== null && job.serverId !== undefined
        ? `Job #${job.id} · server #${job.serverId} · ${exportPresetLabel(job.preset)}`
        : `Job #${job.id} · ${exportPresetLabel(job.preset)}`;
      const stateLabel = job.status === 'running' && job.cancelRequested ? 'Cancelling…' : exportJobStateLabel(job);
      head.append(el('b', null, title), el('span', null, stateLabel));
      const path = el('div', 'export-progress-path', job.output);
      const msg = el('div', 'export-progress-msg');
      if (job.status === 'running') {
        const pct = hasProgress ? ` · ${Math.round(clamp01(job.progress) * 100)}%` : '';
        msg.textContent = job.cancelRequested ? 'Cancelling — stopping ffmpeg and removing partial output…' : `ffmpeg ${job.args.join(' ')}${pct}`;
      } else if (job.status === 'ok') {
        const bits = [isFiniteNumber(job.size) ? `Saved ${formatBytes(job.size)} (${job.size} bytes)` : 'Saved (size unavailable)'];
        if (job.streamCopy) bits.push('stream copy (no re-encode)');
        else if (job.encoder) bits.push(`encoder ${job.encoder}${job.hardware ? ' (hardware)' : ' (cpu)'}`);
        if (job.toneMap && isFiniteNumber(job.toneMap.frames)) bits.push(`tone-map ${job.toneMap.frames} frame(s) (cpu-lut)`);
        if (job.hwFallbackReason) bits.push(`fallback: ${job.hwFallbackReason}`);
        msg.textContent = bits.join(' · ');
      } else {
        msg.textContent = job.error || (job.status === 'cancelled' ? 'Cancelled' : 'Export failed');
      }
      const bar = el('div', 'export-progress-bar');
      const fill = el('span');
      if (hasProgress) fill.style.width = `${Math.round(clamp01(job.progress) * 100)}%`;
      bar.append(fill);
      const actions = el('div', 'export-progress-actions');
      if (job.status === 'running') {
        const cancel = el('button', 'btn btn-ghost btn-xs', job.cancelRequested ? 'Cancelling…' : 'Cancel');
        cancel.type = 'button';
        cancel.dataset.exportCancel = String(job.id);
        cancel.disabled = !!job.cancelRequested;
        cancel.title = `Cancel export job #${job.id} — kills the server-side ffmpeg process and removes partial output`;
        actions.append(cancel);
      }
      if (job.status === 'ok' || job.status === 'error' || job.status === 'cancelled') {
        const reveal = el('button', 'btn btn-ghost btn-xs', 'Reveal');
        reveal.type = 'button';
        reveal.dataset.exportReveal = String(job.id);
        reveal.title = `Reveal ${job.output} in the file manager`;
        actions.append(reveal);
      }
      row.append(head, path, msg, bar, actions);
      list.append(row);
    }
  }

  function openExportProgress() {
    renderExportProgress();
    openDialog('export-progress-dialog');
  }

  function openExportDetails() {
    const errorBox = $('export-error');
    hideBanner(errorBox);
    const state = exportFormState();
    if (!state.ok) {
      showBanner(errorBox, state.error);
      if (state.focus && $(state.focus)) $(state.focus).focus();
      setStatus(`Export details: ${state.error}`, 'error');
      return;
    }
    view.exportConfirm = {
      input: state.input, output: state.output, preset: state.preset,
      start: state.start, end: state.end, args: state.args,
    };
    const box = $('export-confirm-rows');
    box.replaceChildren();
    const lines = exportSummaryLines(state.doc, state);
    for (const [key, label, value] of lines) {
      const row = el('div', 'export-confirm-row');
      row.dataset.exportRow = key;
      const edit = el('button', 'export-confirm-edit', 'Edit');
      edit.type = 'button';
      edit.dataset.exportEdit = key;
      edit.title = `Edit ${label.replace(/:$/, '')} parameters in the Export dock`;
      row.append(el('span', 'export-confirm-label', label), el('span', 'export-confirm-value', value), edit);
      box.append(row);
    }
    $('export-confirm-args').textContent = `ffmpeg -y -i "${state.input}" ${state.args.join(' ')} "${state.output}"`;
    hideBanner($('export-details-error'));
    openDialog('export-details-dialog');
  }

  function editExportRow(kind) {
    const focusMap = {
      container: 'export-output',
      video: 'export-preset',
      audio: 'export-preset',
      timecode: 'export-start',
      restrictions: 'export-end',
    };
    const hintMap = {
      container: 'Output path and preset container',
      video: 'Export preset video codec',
      audio: 'Export preset audio codec',
      timecode: 'Start / End trim fields',
      restrictions: 'End trim field and Analysis warnings',
    };
    closeDialog('export-details-dialog');
    openTool('export');
    const target = $(focusMap[kind]);
    if (target) {
      target.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
      target.focus();
    }
    setStatus(`Export Details ▸ Edit ${kind} — adjust ${hintMap[kind] || ''} in the Export dock.`, 'info');
  }

  async function runExport() {
    openExportDetails();
  }

  function logTransfer(message) {
    if (!view.prefs || !view.prefs.logTransfer) return;
    if (typeof appendConsoleSystem === 'function') appendConsoleSystem(`Transfer ▸ ${message}`);
  }

  function buildAsyncExportRequest(pending) {
    const request = { input: pending.input, output: pending.output, args: pending.args.slice() };
    const ov = currentOverrides();
    const hasOverrideCodec = typeof ov.codec === 'string' && !!ov.codec;
    const copyPreset = pending.preset === 'copy' && !hasOverrideCodec;
    if (view.prefs.hwDecode && !copyPreset) request.hw_decode = 'auto';
    const hwInfo = view.hwaccel ? hwaccelSummary(view.hwaccel) : { available: false };
    const overrideCodec = typeof ov.codec === 'string' && ['h264', 'hevc', 'av1', 'vp9'].includes(ov.codec) ? ov.codec : null;
    const presetCodec = pending.preset === 'mp4-h264-aac' ? 'h264' : pending.preset === 'webm-vp9-opus' ? 'vp9' : null;
    const hwCodec = overrideCodec || (presetCodec && !hasOverrideCodec ? presetCodec : null);
    if (view.prefs.hwRender && hwInfo.available && hwCodec && !copyPreset) {
      request.args = stripCpuVideoEncodeArgs(request.args);
      request.hwaccel = 'auto';
      request.codec = hwCodec;
      request.prefer = 'auto';
      if (view.prefs.hwDecode) request.hw_decode = 'auto';
      if (typeof ov.bitrate === 'string' && ov.bitrate) request.bitrate = ov.bitrate;
    }
    if (!view.prefs.hwDecode) delete request.hw_decode;
    return request;
  }

  function refreshExportBusy() {
    view.exportBusy = view.exportJobs.some((job) => job.status === 'running');
  }

  function finishExportJob(job, serverJob, err) {
    job.finishedAt = Date.now();
    if (job.status === 'ok') {
      if (serverJob && isFiniteNumber(serverJob.size)) job.size = serverJob.size;
      job.progress = 1;
      if (serverJob && typeof serverJob.encoder === 'string') job.encoder = serverJob.encoder;
      if (serverJob && typeof serverJob.hardware === 'boolean') job.hardware = serverJob.hardware;
      if (serverJob && typeof serverJob.stream_copy === 'boolean') job.streamCopy = serverJob.stream_copy;
      if (serverJob && typeof serverJob.hw_fallback_reason === 'string') job.hwFallbackReason = serverJob.hw_fallback_reason;
      if (serverJob && serverJob.tone_map && typeof serverJob.tone_map === 'object') job.toneMap = serverJob.tone_map;
      setConnection('online', 'API online');
      let extra = '';
      if (job.streamCopy) extra += ' · stream copy (no re-encode)';
      else if (job.encoder) extra += ` · encoder ${job.encoder}${job.hardware ? ' (hardware)' : ' (cpu)'}`;
      if (job.toneMap && isFiniteNumber(job.toneMap.frames)) extra += ` · tone-map ${job.toneMap.frames} frame(s) (cpu-lut)`;
      if (job.hwFallbackReason) extra += ` · fallback: ${job.hwFallbackReason}`;
      setStatus(`Export #${job.id} complete → ${job.output}${job.size !== null ? ` (${formatBytes(job.size)})` : ''}${extra}`, 'ok');
      logTransfer(`done #${job.id}${job.serverId ? ` server #${job.serverId}` : ''} ${job.output}${job.size !== null ? ` (${job.size} bytes)` : ''}${extra}`);
    } else if (job.status === 'cancelled') {
      job.progress = null;
      setStatus(`Export #${job.id} cancelled — server ffmpeg process stopped and partial output removed.`, 'info');
      logTransfer(`cancelled #${job.id}${job.serverId ? ` server #${job.serverId}` : ''} ${job.output}`);
    } else {
      job.status = 'error';
      if (!job.error) job.error = err && err.message ? err.message : 'Export failed';
      setStatus(`Export #${job.id} failed: ${job.error}`, 'error');
      logTransfer(`error #${job.id} ${job.output}: ${job.error}`);
      if (err && err.status === undefined) setConnection('offline', 'API offline');
    }
    refreshExportBusy();
    updateExportControls();
    renderExportJobs();
  }

  function scheduleExportPoll(job) {
    window.setTimeout(() => pollExportJob(job), 250);
  }

  async function pollExportJob(job) {
    if (job.status !== 'running' || job.serverId === null || job.serverId === undefined) return;
    try {
      const data = await fetchJson(`/api/export/status?id=${job.serverId}`);
      const st = data.job || data;
      if (job.status !== 'running') return;
      if (isFiniteNumber(st.progress)) job.progress = st.progress;
      if (typeof st.encoder === 'string') job.encoder = st.encoder;
      if (typeof st.hardware === 'boolean') job.hardware = st.hardware;
      if (typeof st.stream_copy === 'boolean') job.streamCopy = st.stream_copy;
      if (typeof st.hw_fallback_reason === 'string') job.hwFallbackReason = st.hw_fallback_reason;
      if (st.tone_map && typeof st.tone_map === 'object') job.toneMap = st.tone_map;
      if (st.hw_decode) job.hwDecode = st.hw_decode;
      if (st.status && st.status !== 'running') {
        job.status = st.status;
        job.size = isFiniteNumber(st.size) ? st.size : null;
        job.error = st.error || '';
        finishExportJob(job, st);
        return;
      }
      renderExportJobs();
      setConnection('online', 'API online');
    } catch (err) {
      if (job.status !== 'running') return;
      if (err.status === 404) {
        job.error = 'Server lost track of this export job';
        job.status = 'error';
        finishExportJob(job, null, err);
        return;
      }
      /* transient network error: keep polling */
    }
    if (job.status === 'running') scheduleExportPoll(job);
  }

  async function performExport(pending) {
    const { input, output, preset, args } = pending;
    if (view.prefs.hwRender && !view.hwaccelChecked) {
      await loadHwaccelAvailability();
    }
    const request = buildAsyncExportRequest(pending);
    const id = ++view.exportSeq;
    const job = {
      id, preset, input, output, args: request.args,
      status: 'running', progress: null, size: null, error: '', cancelRequested: false,
      startedAt: Date.now(), serverId: null, encoder: null, hardware: null, hwDecode: null,
      streamCopy: false, hwFallbackReason: null, toneMap: null,
    };
    view.exportJobs.unshift(job);
    refreshExportBusy();
    updateExportControls();
    renderExportJobs();
    openExportProgress();
    setStatus(`Export #${id} running — ${exportPresetLabel(preset)} → ${output}`, 'info');
    logTransfer(`start #${id} ${preset} ${input} → ${output}`);
    try {
      let data;
      try {
        data = await postJson('/api/export/start', request);
      } catch (err) {
        if (err.status === 404 || err.status === 405) {
          // Compatibility fallback for servers without async job routes:
          // the synchronous /api/transcode contract still works.
          const syncData = await fetchJson('/api/transcode', {
            method: 'POST',
            headers: { 'Content-Type': 'application/json' },
            body: JSON.stringify(request),
          });
          data = { kind: 'export job', id: null, status: 'ok', job: { id: null, status: 'ok', size: syncData.size } };
        } else {
          throw err;
        }
      }
      const serverJob = data.job || data;
      job.serverId = isFiniteNumber(serverJob.id) ? serverJob.id : (isFiniteNumber(data.id) ? data.id : null);
      if (job.serverId === null) {
        job.status = serverJob.status || 'ok';
        job.size = isFiniteNumber(serverJob.size) ? serverJob.size : null;
        job.error = serverJob.error || '';
        finishExportJob(job, serverJob);
        return;
      }
      if (typeof serverJob.encoder === 'string') job.encoder = serverJob.encoder;
      setStatus(`Export #${id} started — server job #${job.serverId} (${exportPresetLabel(preset)}) → ${output}`, 'info');
      scheduleExportPoll(job);
    } catch (err) {
      job.status = 'error';
      job.error = err.message;
      finishExportJob(job, null, err);
    }
  }

  function confirmExportDetails() {
    const pending = view.exportConfirm;
    if (!pending) {
      closeDialog('export-details-dialog');
      return;
    }
    if (view.exportBusy) {
      showBanner($('export-details-error'), 'An export is already running.');
      return;
    }
    closeDialog('export-details-dialog');
    performExport(pending);
  }

  async function cancelExportJob(id) {
    const job = view.exportJobs.find((item) => item.id === id);
    if (!job || job.status !== 'running' || job.cancelRequested) return;
    job.cancelRequested = true;
    if (job.serverId === null || job.serverId === undefined) {
      job.status = 'cancelled';
      job.error = 'Cancelled by user';
      finishExportJob(job, null);
      return;
    }
    renderExportJobs();
    setStatus(`Export #${id} cancel requested — stopping server job #${job.serverId} and removing partial output.`, 'info');
    try {
      const data = await postJson('/api/export/cancel', { id: job.serverId });
      const st = data.job || data;
      if (st && st.status && st.status !== 'running') {
        job.status = st.status;
        job.error = st.error || (st.status === 'cancelled' ? 'Cancelled by user' : '');
        finishExportJob(job, st);
        return;
      }
      scheduleExportPoll(job);
    } catch (err) {
      job.cancelRequested = false;
      setStatus(`Cancel request failed: ${err.message}`, 'error');
      renderExportJobs();
    }
  }

  async function revealExportJob(id) {
    const job = view.exportJobs.find((item) => item.id === id);
    if (!job) return;
    try {
      const data = await postJson('/api/reveal', { path: job.output });
      setStatus(`Revealed ${data.path || job.output} in ${baseName(data.directory || '') || 'the file manager'}.`, 'ok');
    } catch (err) {
      let copied = false;
      try {
        await copyText(job.output, 'output path');
        copied = true;
      } catch (_) {
        copied = false;
      }
      setStatus(`Reveal failed: ${err.message}${copied ? ' — output path copied to clipboard' : ''}`, 'error');
    }
  }

  function clearExportJobs() {
    if (view.exportJobs.some((job) => job.status === 'running')) {
      setStatus('Cannot clear while an export job is running.', 'error');
      return;
    }
    view.exportJobs = [];
    refreshExportBusy();
    updateExportControls();
    renderExportJobs();
    postJson('/api/export/clear', {}).catch(() => {});
    setStatus('Export job list cleared.', 'info');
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
    const audioLock = !!view.prefs.externalAudioLock;
    const muteBtn = $('t-mute');
    muteBtn.disabled = !canAudio || audioLock;
    const muted = !!(el && el.muted);
    muteBtn.setAttribute('aria-pressed', muted ? 'true' : 'false');
    muteBtn.title = audioLock
      ? 'Locked by Preferences ▸ Audio ▸ External audio lock'
      : canAudio ? (muted ? 'Unmute player audio' : 'Mute player audio') : 'No playable audio element';
    const volume = $('volume');
    volume.disabled = !canAudio || audioLock;
    volume.title = audioLock ? 'Locked by Preferences ▸ Audio ▸ External audio lock' : 'Playback volume';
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
    if (view.prefs && view.prefs.externalAudioLock) {
      setStatus('External audio lock is on (Preferences ▸ Audio) — Mute and volume are locked.', 'error');
      return;
    }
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
      case 'new-test-signal':
        openSignalDialog();
        setStatus('New Test Signal — configure Video, Audio and Duration, then OK to render.', 'info');
        break;
      case 'add-metadata':
        openAddMetadataDialog();
        break;
      case 'support-info':
        openSupportDialog();
        setStatus('Support Information — enter an optional case number, then Reveal.', 'info');
        break;
      case 'export-progress':
        openExportProgress();
        break;
      case 'itunes-package':
        openItunesMetadataDialog();
        setStatus('iTunes Store Package — fill metadata and Continue to validate.', 'info');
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
      view.chapterEdit = null;
      view.flagEdit = null;
      view.edits = defaultEdits();
      view.watchStamp = `${isFiniteNumber(payload.size) ? payload.size : ''}:${isFiniteNumber(payload['file modified unix']) ? payload['file modified unix'] : ''}`;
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
      const edits = data.edits && typeof data.edits === 'object' ? data.edits : defaultEdits();
      const signature = JSON.stringify([doc, analysis, edits]);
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
      view.edits = edits;
      if (doc && !view.watchStamp) {
        view.watchStamp = `${isFiniteNumber(doc.size) ? doc.size : ''}:${isFiniteNumber(doc['file modified unix']) ? doc['file modified unix'] : ''}`;
      }
      if (!doc) view.watchStamp = '';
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

  async function checkGrowingFile() {
    if (!view.prefs.watchGrowing || view.watchBusy || !view.doc || view.screen !== 'workspace') return;
    const path = view.doc.path;
    if (!path) return;
    view.watchBusy = true;
    try {
      const info = await fetchJson(`/api/watch?path=${encodeURIComponent(path)}`);
      const stamp = `${isFiniteNumber(info.size) ? info.size : ''}:${isFiniteNumber(info.modified_unix) ? info.modified_unix : ''}`;
      if (view.watchStamp && stamp !== view.watchStamp) {
        const oldStamp = view.watchStamp;
        view.watchStamp = stamp;
        setStatus(`Growing file changed on disk (${oldStamp} → ${stamp}) — reloading ${baseName(path)}…`, 'info');
        await inspectFile(path);
      } else if (!view.watchStamp) {
        view.watchStamp = stamp;
      }
    } catch (_) {
      /* watch failures are silent; the file may be mid-rename or removed */
    } finally {
      view.watchBusy = false;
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
      const docApply = event.target.closest('[data-doc-apply]');
      if (docApply && !docApply.disabled) {
        applyDocEdit(docApply);
        return;
      }
      const metaRemove = event.target.closest('[data-metadata-remove]');
      if (metaRemove && !metaRemove.disabled) {
        const index = Number(metaRemove.dataset.metadataRemove);
        documentEdit({ field: 'metadata', action: 'remove', index }, `Session metadata entry ${index + 1} removed`);
        return;
      }
      const chapterGo = event.target.closest('[data-chapter-go]');
      if (chapterGo) {
        const chapter = (currentEdits().chapters || [])[Number(chapterGo.dataset.chapterGo)];
        if (chapter && isFiniteNumber(chapter.start_ms)) {
          const sec = chapter.start_ms / 1000;
          if (seekTo(sec)) setStatus(`Chapter "${chapter.title || ''}" → ${formatTimecode(sec, fpsRate())}`, 'ok');
          else setStatus(`Chapter "${chapter.title || ''}" at ${formatDuration(chapter.start_ms)} (no seekable player loaded)`, 'info');
        }
        return;
      }
      const chapterEdit = event.target.closest('[data-chapter-edit]');
      if (chapterEdit) {
        view.chapterEdit = Number(chapterEdit.dataset.chapterEdit);
        renderInspector();
        const input = $('chapter-title');
        if (input) input.focus();
        return;
      }
      const chapterRemove = event.target.closest('[data-chapter-remove]');
      if (chapterRemove) {
        const index = Number(chapterRemove.dataset.chapterRemove);
        view.chapterEdit = null;
        documentEdit({ field: 'chapter', action: 'remove', index }, `Chapter ${index + 1} removed`);
        return;
      }
      const chapterCancel = event.target.closest('[data-chapter-cancel]');
      if (chapterCancel) {
        view.chapterEdit = null;
        renderInspector();
        return;
      }
      const flagGo = event.target.closest('[data-flag-go]');
      if (flagGo) {
        const flag = (currentEdits().flags || [])[Number(flagGo.dataset.flagGo)];
        if (flag && isFiniteNumber(flag.start_ms)) {
          const sec = flag.start_ms / 1000;
          if (seekTo(sec)) setStatus(`Flag "${flag.title || ''}" → ${formatTimecode(sec, fpsRate())}`, 'ok');
          else setStatus(`Flag "${flag.title || ''}" at ${formatDuration(flag.start_ms)} (no seekable player loaded)`, 'info');
        }
        return;
      }
      const flagEdit = event.target.closest('[data-flag-edit]');
      if (flagEdit) {
        view.flagEdit = Number(flagEdit.dataset.flagEdit);
        renderInspector();
        const input = $('flag-title');
        if (input) input.focus();
        return;
      }
      const flagRemove = event.target.closest('[data-flag-remove]');
      if (flagRemove) {
        const index = Number(flagRemove.dataset.flagRemove);
        view.flagEdit = null;
        documentEdit({ field: 'flag', action: 'remove', index }, `Flag ${index + 1} removed`);
        return;
      }
      const flagCancel = event.target.closest('[data-flag-cancel]');
      if (flagCancel) {
        view.flagEdit = null;
        renderInspector();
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
      const soloBox = event.target.closest('[data-audio-solo]');
      if (soloBox) {
        const index = Number(soloBox.dataset.audioSolo);
        documentEdit({ field: 'audio', index, value: { solo: !!soloBox.checked } }, `Audio track ${index + 1} solo ${soloBox.checked ? 'on' : 'off'}`);
        return;
      }
      const box = event.target.closest('[data-audio-mute]');
      if (!box) return;
      const index = Number(box.dataset.audioMute);
      const el = mediaEl();
      if (el && index === 0 && !view.prefs.externalAudioLock) {
        el.muted = !!box.checked;
        updateTransportState();
        if (view.overlays) renderOverlays();
      }
      if (view.inspectorMode === 'edit') {
        documentEdit({ field: 'audio', index, value: { mute: !!box.checked } }, `Audio track ${index + 1} mute ${box.checked ? 'on' : 'off'}`);
      } else {
        setStatus(el && el.muted ? 'Audio muted from Inspector.' : 'Audio unmuted from Inspector.', 'info');
        if (view.inspectorTab === 'audio') renderInspector();
      }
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
      clear.addEventListener('click', clearExportJobs);
    }
    const progressOpen = $('export-progress-open');
    if (progressOpen) progressOpen.addEventListener('click', openExportProgress);
    const detailsCancel = $('export-details-cancel');
    if (detailsCancel) detailsCancel.addEventListener('click', () => closeDialog('export-details-dialog'));
    const detailsConfirm = $('export-details-confirm');
    if (detailsConfirm) detailsConfirm.addEventListener('click', confirmExportDetails);
    const confirmRows = $('export-confirm-rows');
    if (confirmRows) {
      confirmRows.addEventListener('click', (event) => {
        const edit = event.target.closest('[data-export-edit]');
        if (edit) editExportRow(edit.dataset.exportEdit);
      });
    }
    const progressClose = $('export-progress-close');
    if (progressClose) progressClose.addEventListener('click', () => closeDialog('export-progress-dialog'));
    const progressClear = $('export-progress-clear');
    if (progressClear) progressClear.addEventListener('click', clearExportJobs);
    const progressList = $('export-progress-list');
    if (progressList) {
      progressList.addEventListener('click', (event) => {
        const cancel = event.target.closest('[data-export-cancel]');
        if (cancel) {
          cancelExportJob(Number(cancel.dataset.exportCancel));
          return;
        }
        const reveal = event.target.closest('[data-export-reveal]');
        if (reveal) revealExportJob(Number(reveal.dataset.exportReveal));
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

  /* ------------------------------------------------------ new test signal */

  function readSignalForm() {
    const num = (id) => {
      const input = $(id);
      if (!input) return NaN;
      const raw = String(input.value).trim();
      if (raw === '') return NaN;
      return Number(raw);
    };
    const overlays = Array.from(document.querySelectorAll('.signal-overlays input[type="checkbox"]'))
      .filter((box) => box.checked)
      .map((box) => box.value);
    return {
      output: $('signal-output') ? $('signal-output').value.trim() : '',
      video: {
        width: num('signal-width'),
        height: num('signal-height'),
        frame_rate: Number($('signal-fps') ? $('signal-fps').value : NaN),
        pixel_format: $('signal-pixfmt') ? $('signal-pixfmt').value : '',
        field_order: $('signal-field') ? $('signal-field').value : '',
        pixel_aspect_ratio: $('signal-par') ? $('signal-par').value.trim() : '',
        color_space: $('signal-colorspace') ? $('signal-colorspace').value : '',
        range: $('signal-range') ? $('signal-range').value : '',
        transfer: $('signal-transfer') ? $('signal-transfer').value : '',
        base_pattern: $('signal-pattern') ? $('signal-pattern').value : '',
        matte: $('signal-matte') ? $('signal-matte').value : '',
        overlays,
        burn_in: $('signal-burnin') ? $('signal-burnin').value.trim() : '',
        qr_ecc: $('signal-qr-ecc') ? $('signal-qr-ecc').value : 'l',
      },
      audio: {
        include: $('signal-audio-include') ? $('signal-audio-include').checked : false,
        sample_rate: num('signal-audio-rate'),
        format: $('signal-audio-format') ? $('signal-audio-format').value : '',
        channels: num('signal-audio-channels'),
        content: $('signal-audio-content') ? $('signal-audio-content').value : '',
        tone_frequency: num('signal-audio-tone'),
        attenuation_db: num('signal-audio-atten'),
      },
      duration: {
        hours: num('signal-hours'),
        minutes: num('signal-minutes'),
        seconds: num('signal-seconds'),
        frames: num('signal-frames'),
      },
    };
  }

  function validateSignalForm(spec) {
    const errors = [];
    const isInt = (n) => Number.isInteger(n);
    const output = String(spec.output || '').trim();
    const ext = extOf(output);
    const container = ['mp4', 'm4v', 'mov'].includes(ext) ? 'mp4' : ['ts', 'm2ts', 'mts'].includes(ext) ? 'mpegts' : ext === 'wav' ? 'wav' : null;
    if (!output) errors.push('Output file is required.');
    else if (output.includes('\0')) errors.push('Output file must not contain NUL bytes.');
    else if (!container) errors.push('Output file must end in .mp4, .mov, .ts, .m2ts or .wav.');
    const v = spec.video;
    if (!isInt(v.width) || v.width < 16 || v.width > 7680 || v.width % 2 !== 0) errors.push('Width must be an even whole number between 16 and 7680.');
    if (!isInt(v.height) || v.height < 16 || v.height > 4320 || v.height % 2 !== 0) errors.push('Height must be an even whole number between 16 and 4320.');
    if (!Number.isFinite(v.frame_rate) || !SIGNAL_FPS.some((fps) => Math.abs(fps - v.frame_rate) < 0.001)) errors.push('Frame rate must be one of 23.976, 24, 25, 29.97, 30, 50, 59.94 or 60.');
    if (!SIGNAL_PIXFMT.includes(v.pixel_format)) errors.push('Pixel format must be yuv420p, yuv422p or yuv444p.');
    if (!SIGNAL_FIELD.includes(v.field_order)) errors.push('Field order must be progressive, tff or bff.');
    const parMatch = /^(\d+)\s*:\s*(\d+)$/.exec(v.pixel_aspect_ratio || '');
    if (!parMatch) errors.push('Pixel aspect ratio must look like "1:1" (two positive whole numbers).');
    else {
      const ph = Number(parMatch[1]);
      const pv = Number(parMatch[2]);
      if (!(ph >= 1 && ph <= 1000 && pv >= 1 && pv <= 1000)) errors.push('Pixel aspect ratio values must be between 1 and 1000.');
    }
    if (!SIGNAL_COLOR.includes(v.color_space)) errors.push('Color space must be bt709, bt601 or bt2020.');
    if (!SIGNAL_RANGE.includes(v.range)) errors.push('Range must be limited or full.');
    if (!SIGNAL_TRANSFER.includes(v.transfer)) errors.push('Transfer must be bt709, srgb, smpte2084 or arib-std-b67.');
    if (!SIGNAL_PATTERNS.includes(v.base_pattern)) errors.push('Base pattern must be bars, gradient, checker or solid.');
    if (!/^#[0-9a-fA-F]{6}$/.test(v.matte || '')) errors.push('Matte color must be a hex colour like #101820.');
    if ((v.burn_in || '').length > 32) errors.push('Burn-in text must be 32 characters or fewer.');
    if (Array.from(v.burn_in || '').some((ch) => ch.charCodeAt(0) < 32 || ch.charCodeAt(0) > 126)) errors.push('Burn-in text must contain printable ASCII characters.');
    if ((v.overlays || []).some((o) => !SIGNAL_OVERLAYS.includes(o))) errors.push('Overlays contain an unknown entry.');
    if (!['l', 'm', 'q', 'h'].includes(String(v.qr_ecc || '').toLowerCase())) errors.push('QR error correction must be L, M, Q or H.');
    const a = spec.audio;
    if (!SIGNAL_RATES.includes(a.sample_rate)) errors.push('Audio sample rate is not supported.');
    if (!SIGNAL_AUDIO_FORMATS.includes(a.format)) errors.push('Audio format must be pcm_s16le, pcm_s24le or pcm_f32le.');
    if (!isInt(a.channels) || a.channels < 1 || a.channels > 8) errors.push('Audio channels must be between 1 and 8.');
    if (!SIGNAL_AUDIO_CONTENTS.includes(a.content)) errors.push('Audio content must be tone, sweep, silence or noise.');
    if (!Number.isFinite(a.tone_frequency) || a.tone_frequency < 20 || a.tone_frequency > 20000) errors.push('Tone frequency must be between 20 and 20000 Hz.');
    if (!Number.isFinite(a.attenuation_db) || a.attenuation_db < 0 || a.attenuation_db > 60) errors.push('Attenuation must be between 0 and 60 dB.');
    if (container === 'wav' && !a.include) errors.push('Audio must be included for WAV output.');
    const d = spec.duration;
    if (!isInt(d.hours) || d.hours < 0 || d.hours > 23) errors.push('Duration hours must be a whole number between 0 and 23.');
    if (!isInt(d.minutes) || d.minutes < 0 || d.minutes > 59) errors.push('Duration minutes must be a whole number between 0 and 59.');
    if (!isInt(d.seconds) || d.seconds < 0 || d.seconds > 59) errors.push('Duration seconds must be a whole number between 0 and 59.');
    if (!isInt(d.frames) || d.frames < 0 || d.frames > 999) errors.push('Duration frames must be a whole number between 0 and 999.');
    let totalFrames = 0;
    let totalSeconds = 0;
    if (!errors.length) {
      const fps = v.frame_rate;
      const base = d.hours * 3600 + d.minutes * 60 + d.seconds;
      totalSeconds = base + d.frames / fps;
      totalFrames = Math.round(base * fps) + d.frames;
      if (totalFrames < 1) errors.push('Duration must be at least one frame.');
      else if (totalSeconds > SIGNAL_MAX_SECONDS) errors.push(`Duration must not exceed ${SIGNAL_MAX_SECONDS} seconds.`);
    }
    return { errors, container, totalFrames, totalSeconds };
  }

  function syncSignalResolutionPreset() {
    const preset = $('signal-res-preset');
    if (!preset) return;
    const current = `${$('signal-width').value}x${$('signal-height').value}`;
    const match = Array.from(preset.options).find((option) => option.value === current);
    preset.value = match ? current : 'custom';
  }

  function syncSignalOutputExt() {
    const output = $('signal-output');
    const container = $('signal-container');
    if (!output || !container) return;
    const raw = output.value.trim();
    if (!raw) return;
    const extMap = { mp4: 'mp4', ts: 'ts', wav: 'wav' };
    const want = extMap[container.value] || 'mp4';
    const dot = raw.lastIndexOf('.');
    const slash = Math.max(raw.lastIndexOf('/'), raw.lastIndexOf('\\'));
    if (dot > slash) output.value = `${raw.slice(0, dot)}.${want}`;
    else output.value = `${raw}.${want}`;
  }

  function updateSignalValidation() {
    const spec = readSignalForm();
    const result = validateSignalForm(spec);
    const box = $('signal-validation');
    const ok = $('signal-ok');
    const busy = !!view.signalBusy;
    if (!box) return result;
    box.classList.remove('is-error', 'is-ok');
    if (result.errors.length) {
      box.textContent = `${result.errors[0]}${result.errors.length > 1 ? ` (+${result.errors.length - 1} more)` : ''}`;
      box.classList.add('is-error');
    } else {
      box.textContent = `${result.totalFrames} frame(s) · ${result.totalSeconds.toFixed(3)} s · ${spec.video.width}×${spec.video.height} ${spec.video.pixel_format} ${spec.video.frame_rate.toFixed(3)} fps · ${result.container.toUpperCase()}${spec.audio.include ? ` · audio ${spec.audio.sample_rate} Hz ${spec.audio.format} ${spec.audio.channels}ch ${spec.audio.content}` : ' · no audio'} · ${spec.video.overlays.length} overlay(s)${spec.video.overlays.includes('qr') ? ` · QR ECC ${String(spec.video.qr_ecc || 'l').toUpperCase()}` : ''}`;
      box.classList.add('is-ok');
    }
    if (ok) ok.disabled = busy || result.errors.length > 0;
    return result;
  }

  function openSignalDialog() {
    const dialog = $('signal-dialog');
    if (!dialog) return;
    hideBanner($('signal-error'));
    const output = $('signal-output');
    if (output) {
      const container = $('signal-container') ? $('signal-container').value : 'mp4';
      const ext = { mp4: 'mp4', ts: 'ts', wav: 'wav' }[container] || 'mp4';
      const dir = view.doc && view.doc.path ? dirName(view.doc.path) : '';
      if (!output.value.trim()) output.value = joinPath(dir, `testsignal.${ext}`);
    }
    syncSignalResolutionPreset();
    updateSignalValidation();
    openDialog(dialog);
    const first = $('signal-output');
    if (first) first.focus();
  }

  async function submitSignal(event) {
    if (event) event.preventDefault();
    if (view.signalBusy) return;
    hideBanner($('signal-error'));
    const spec = readSignalForm();
    const result = validateSignalForm(spec);
    if (result.errors.length) {
      updateSignalValidation();
      showBanner($('signal-error'), result.errors[0]);
      return;
    }
    const ok = $('signal-ok');
    view.signalBusy = true;
    if (ok) { ok.disabled = true; ok.textContent = 'Generating…'; }
    try {
      const data = await postJson('/api/test-signal', spec);
      closeDialog('signal-dialog');
      setConnection('online', 'API online');
      setStatus(`Test signal written — ${data.output} (${data.container || result.container}, ${formatBytes(data.size)}, ${data.frames || 0} frame(s))`, 'ok');
      await inspectFile(data.output || spec.output);
    } catch (err) {
      showBanner($('signal-error'), err.message);
      setStatus(`Test signal failed: ${err.message}`, 'error');
      if (err.status === undefined) setConnection('offline', 'API offline');
    } finally {
      view.signalBusy = false;
      if (ok) { ok.textContent = 'OK'; }
      updateSignalValidation();
    }
  }

  function bindSignalDialog() {
    const form = $('signal-form');
    if (!form) return;
    form.addEventListener('submit', submitSignal);
    $('signal-cancel').addEventListener('click', () => closeDialog('signal-dialog'));
    for (const button of document.querySelectorAll('[data-signal-toggle]')) {
      button.addEventListener('click', () => {
        const name = button.dataset.signalToggle;
        const body = $(`signal-${name}-body`);
        const open = button.getAttribute('aria-expanded') !== 'false';
        button.setAttribute('aria-expanded', open ? 'false' : 'true');
        if (body) body.hidden = open;
      });
    }
    const preset = $('signal-res-preset');
    if (preset) {
      preset.addEventListener('change', () => {
        if (preset.value !== 'custom') {
          const [w, h] = preset.value.split('x');
          $('signal-width').value = w;
          $('signal-height').value = h;
        }
        updateSignalValidation();
      });
    }
    for (const id of ['signal-width', 'signal-height']) {
      const input = $(id);
      if (input) input.addEventListener('input', syncSignalResolutionPreset);
    }
    const container = $('signal-container');
    if (container) container.addEventListener('change', syncSignalOutputExt);
    form.addEventListener('input', () => {
      hideBanner($('signal-error'));
      updateSignalValidation();
    });
    form.addEventListener('change', () => {
      hideBanner($('signal-error'));
      updateSignalValidation();
    });
  }

  /* ------------------------------- add metadata, support, iTunes dialogs */

  function openAddMetadataDialog() {
    if (!view.doc) {
      setStatus('Open a document before adding metadata.', 'error');
      return;
    }
    hideBanner($('add-metadata-error'));
    $('add-metadata-name').value = '';
    $('add-metadata-key').value = '';
    $('add-metadata-value').value = '';
    openDialog('add-metadata-dialog');
    $('add-metadata-name').focus();
  }

  async function submitAddMetadata(event) {
    if (event) event.preventDefault();
    hideBanner($('add-metadata-error'));
    const name = $('add-metadata-name').value.trim();
    const key = $('add-metadata-key').value.trim();
    const value = $('add-metadata-value').value.trim();
    if (!name) {
      showBanner($('add-metadata-error'), 'Name is required.');
      $('add-metadata-name').focus();
      return;
    }
    const button = $('add-metadata-add');
    button.disabled = true;
    const ok = await documentEdit({
      field: 'metadata',
      action: 'add',
      value: key ? { name, key, value } : { name, value },
    }, `Metadata added: ${name}`);
    button.disabled = false;
    if (ok) {
      closeDialog('add-metadata-dialog');
    } else {
      showBanner($('add-metadata-error'), 'Add metadata failed — see the status strip for details.');
    }
  }

  function bindMetadataDialog() {
    const form = $('add-metadata-form');
    if (!form) return;
    form.addEventListener('submit', submitAddMetadata);
    $('add-metadata-cancel').addEventListener('click', () => closeDialog('add-metadata-dialog'));
    $('add-metadata-key').addEventListener('input', () => {
      if ($('add-metadata-key').value.trim()) $('add-metadata-key').dataset.touched = '1';
    });
  }

  function buildSupportReport() {
    const doc = view.doc;
    const report = {
      kind: 'opensight support information',
      generated: new Date().toISOString(),
      case_number: ($('support-case') ? $('support-case').value.trim() : '') || null,
      product: 'OpenSight',
      version: view.version,
      user_agent: navigator.userAgent,
      preferences: view.prefs,
      document_open: !!doc,
      document: doc ? {
        path: doc.path,
        format: doc.format,
        size: doc.size,
        estimated_duration_ms: estDurationMs(),
        track_counts: {
          video: trackCount('video'),
          audio: trackCount('audio'),
          subtitles: trackCount('subtitle'),
        },
        video_colour: Array.isArray(doc.videoColour) ? doc.videoColour : null,
        audio_tracks: Array.isArray(doc.audioTracks) ? doc.audioTracks : null,
        subtitle_codecs: Array.isArray(doc.subtitleCodecs) ? doc.subtitleCodecs : null,
      } : null,
      edits: currentEdits(),
      analysis: view.analysis,
      engine: view.engine,
    };
    return JSON.stringify(report, null, 2);
  }

  function revealSupportInfo() {
    const text = buildSupportReport();
    const pre = $('support-output');
    pre.textContent = text;
    pre.hidden = false;
    const findings = view.analysis && Array.isArray(view.analysis.findings) ? view.analysis.findings.length : 0;
    $('support-status').textContent = `Revealed ${text.length} characters · ${view.doc ? 'document attached' : 'no document'} · ${findings} analysis finding(s)`;
    setStatus('Support Information revealed — local report only; nothing was uploaded.', 'info');
  }

  function openSupportDialog() {
    const dialog = $('support-dialog');
    if (!dialog) return;
    $('support-output').hidden = true;
    $('support-output').textContent = '';
    $('support-status').textContent = '';
    openDialog(dialog);
    $('support-case').focus();
  }

  function bindSupportDialog() {
    const reveal = $('support-reveal');
    if (reveal) reveal.addEventListener('click', revealSupportInfo);
    const copy = $('support-copy');
    if (copy) {
      copy.addEventListener('click', () => {
        if ($('support-output').hidden) revealSupportInfo();
        copyText($('support-output').textContent, 'support information');
      });
    }
    const close = $('support-close');
    if (close) close.addEventListener('click', () => closeDialog('support-dialog'));
  }

  function populateItunesProfiles() {
    for (const id of ['itunes-profile', 'itunes-validation-profile']) {
      const select = $(id);
      if (!select) continue;
      const current = select.value;
      select.replaceChildren();
      for (const profile of ITUNES_PROFILES) {
        const option = el('option', null, profile.name);
        option.value = String(profile.tag);
        select.append(option);
      }
      select.value = ITUNES_PROFILES.some((p) => String(p.tag) === current) ? current : '8';
    }
  }

  function openItunesMetadataDialog() {
    const dialog = $('itunes-metadata-dialog');
    if (!dialog) return;
    hideBanner($('itunes-metadata-error'));
    populateItunesProfiles();
    if (view.doc && view.doc.path) {
      const assetPath = $('itunes-asset-path');
      if (!assetPath.value.trim()) assetPath.value = view.doc.path;
      const primaryName = $('itunes-primary-name');
      if (!primaryName.value.trim() || primaryName.value.trim() === 'primary.mov') {
        primaryName.value = baseName(view.doc.path) || 'primary.mov';
      }
    }
    openDialog(dialog);
    $('itunes-package-name').focus();
  }

  function collectItunesMetadata() {
    return {
      package_name: $('itunes-package-name').value.trim(),
      provider: $('itunes-provider').value.trim(),
      locale: $('itunes-locale').value.trim(),
      title: $('itunes-title').value.trim(),
      title_locale: $('itunes-title-locale').value.trim(),
      vendor_id: $('itunes-vendor-id').value.trim(),
      asset_type: $('itunes-asset-type').value,
      preview_territory: $('itunes-territory').value.trim(),
      metadata_language: $('itunes-metadata-lang').value.trim(),
      primary_asset_locale: $('itunes-primary-locale').value.trim(),
      primary_asset_name: $('itunes-primary-name').value.trim(),
      profile: Number($('itunes-profile').value),
      asset_path: $('itunes-asset-path').value.trim(),
      timecode_format: $('itunes-timecode-format').value,
      out_dir: $('itunes-out-dir').value.trim(),
    };
  }

  function buildItunesMedia(doc) {
    if (!doc) return null;
    const edits = currentEdits();
    const cedit = edits.color || {};
    const vt = Array.isArray(doc.videoTracks) && doc.videoTracks[0] && typeof doc.videoTracks[0] === 'object' ? doc.videoTracks[0] : null;
    const colour = videoColourInfo(doc, 0);
    const ext = extOf(doc.path);
    const containerMap = {
      'ISO-BMFF': ext === 'mov' ? 'QuickTime MOV' : 'MP4',
      'MPEG-TS': 'MPEG-2 Transport Stream',
      'MPEG-PS': 'MPEG-2 Program Stream',
      'Matroska': 'Matroska',
      'AVI': 'AVI',
      'WAV': 'WAV',
      'MXF': 'MXF',
      'ASF': 'ASF',
      'GXF': 'GXF',
    };
    const media = {};
    if (doc.format) media.container = containerMap[doc.format] || doc.format;
    const vc = trackCount('video');
    if (vc !== null) media.has_video = vc > 0;
    const ac = trackCount('audio');
    if (ac !== null) media.has_audio = ac > 0;
    const vcodec = codecList('video codecs')[0] || doc.videoCodec || (vt && vt.codec) || null;
    if (vcodec) media.video_codec = vcodec;
    const width = (vt && isFiniteNumber(vt.width) && vt.width) || (isFiniteNumber(doc.width) && doc.width) || null;
    const height = (vt && isFiniteNumber(vt.height) && vt.height) || (isFiniteNumber(doc.height) && doc.height) || null;
    if (width) media.width = width;
    if (height) media.height = height;
    if (doc.video && isFiniteNumber(doc.video.width) && !media.width) media.width = doc.video.width;
    if (doc.video && isFiniteNumber(doc.video.height) && !media.height) media.height = doc.video.height;
    const ev = engineVideo();
    if (ev) { media.crop_top = ev.crop_top || 0; media.crop_bottom = ev.crop_bottom || 0; }
    const parEdit = edits.pixel_aspect_ratio;
    const par = parEdit && isFiniteNumber(parEdit.h) && isFiniteNumber(parEdit.v) ? `${parEdit.h}:${parEdit.v}` : (vt && vt.pixelAspect && isFiniteNumber(vt.pixelAspect.hSpacing) ? `${vt.pixelAspect.hSpacing}:${vt.pixelAspect.vSpacing}` : null);
    if (par) media.pixel_aspect_ratio = par;
    if (width && height) {
      const gcd = (a, b) => (b === 0 ? a : gcd(b, a % b));
      const g = gcd(Math.round(width), Math.round(height)) || 1;
      const rw = Math.round(width / g);
      const rh = Math.round(height / g);
      if (rw <= 64 && rh <= 64) media.display_aspect_ratio = `${rw}:${rh}`;
    }
    if (vt && vt.chromaSubsampling) media.chroma_subsampling = vt.chromaSubsampling;
    let colorspace = null;
    if (cedit.matrix === 'bt709') colorspace = 'BT.709';
    else if (cedit.matrix === 'bt601') colorspace = 'BT.601';
    else if (cedit.matrix === 'bt2020nc' || cedit.matrix === 'bt2020c') colorspace = 'BT.2020';
    else if (colour) {
      const names = `${colour.primariesName || ''} ${colour.matrixName || ''} ${colour.transferName || ''}`;
      if (/709/.test(names)) colorspace = 'BT.709';
      else if (/601|170/.test(names)) colorspace = 'BT.601';
      else if (/2020/.test(names)) colorspace = 'BT.2020';
    }
    if (colorspace) media.colorspace = colorspace;
    const fps = docFps(doc);
    if (isFiniteNumber(fps) && fps > 0) media.frame_rate = Math.round(fps * 1000) / 1000;
    if (vt && vt.field && vt.field.fieldOrder) media.scan_order = vt.field.fieldOrder === 1 ? 'progressive' : 'interlaced';
    else media.scan_order = 'progressive';
    const audioTracks = Array.isArray(doc.audioTracks) ? doc.audioTracks : [];
    if (audioTracks.length) {
      media.audio = audioTracks.map((t, i) => {
        const entry = { label: String(t.track || i + 1), codec: t.codec || 'Linear PCM' };
        const ch = isFiniteNumber(t.channels) ? t.channels : (isFiniteNumber(doc.channels) ? doc.channels : null);
        if (ch) entry.channels = ch;
        const sr = isFiniteNumber(t.sampleRate) ? t.sampleRate : (isFiniteNumber(doc['sample rate']) ? doc['sample rate'] : null);
        if (sr) entry.sample_rate = sr;
        const bits = isFiniteNumber(t.bitsPerSample) ? t.bitsPerSample : (isFiniteNumber(t.sampleSize) ? t.sampleSize : (isFiniteNumber(doc['bits per sample']) ? doc['bits per sample'] : null));
        if (bits) entry.bit_depth = bits;
        return entry;
      });
    } else if (doc.format === 'WAV' || isFiniteNumber(doc['sample rate'])) {
      media.audio = [{
        label: '1',
        codec: 'Linear PCM',
        channels: isFiniteNumber(doc.channels) ? doc.channels : 1,
        sample_rate: isFiniteNumber(doc['sample rate']) ? doc['sample rate'] : 48000,
        bit_depth: isFiniteNumber(doc['bits per sample']) ? doc['bits per sample'] : 16,
      }];
    }
    const subCodecs = codecList('subtitleCodecs').length ? codecList('subtitleCodecs') : codecList('subtitle codecs');
    if (subCodecs.length) media.subtitles = subCodecs;
    if (edits.chapters.length) {
      media.chapters = edits.chapters.map((chapter) => ({
        title: chapter.title || '',
        start_frame: Math.round(((chapter.start_ms || 0) / 1000) * fpsRate()),
      }));
    }
    return media;
  }

  async function runItunesValidation() {
    const draft = view.itunesDraft;
    if (!draft) return;
    const profile = Number($('itunes-validation-profile').value);
    const pkg = {
      package_name: draft.package_name,
      asset_type: draft.asset_type,
      provider_name: draft.provider,
      preview_territory: draft.preview_territory,
      metadata_language: draft.metadata_language,
      primary_asset_locale: draft.primary_asset_locale,
      primary_asset_name: draft.primary_asset_name,
      profile,
    };
    const body = { package: pkg };
    const media = buildItunesMedia(view.doc);
    if (media) body.media = media;
    hideBanner($('itunes-validation-error'));
    $('itunes-validation-summary').textContent = 'Validating package metadata…';
    $('itunes-validation-continue').disabled = true;
    $('itunes-build-result').hidden = true;
    try {
      const report = await postJson('/api/itunes/validate', body);
      view.itunesReport = report;
      renderItunesValidation(report);
      setStatus(`iTunes validation — ${report.summary || (report.ok ? 'no problems found.' : 'problems found.')}`, report.ok ? 'ok' : 'info');
    } catch (err) {
      view.itunesReport = null;
      $('itunes-validation-summary').textContent = 'Validation failed.';
      $('itunes-errors-table').replaceChildren();
      showBanner($('itunes-validation-error'), err.message);
      setStatus(`iTunes validation failed: ${err.message}`, 'error');
    }
  }

  function renderItunesValidation(report) {
    const summary = $('itunes-validation-summary');
    summary.textContent = `${report.summary || '0 problems found.'}${report.profile ? ` · Profile: ${report.profile.name}` : ''} · ${report.media_checked ? 'document media summary checked' : 'no media summary'}`;
    const box = $('itunes-errors-table');
    box.replaceChildren();
    const violations = Array.isArray(report.violations) ? report.violations : [];
    if (!violations.length) {
      box.append(el('div', 'itunes-errors-ok', 'No validation errors — the package metadata is valid for this profile.'));
    } else {
      const rows = violations.map((v) => {
        const sev = el('span', `sev-${v.severity || 'error'}`, String(v.severity || 'error').toUpperCase());
        return [sev, v.id || '—', v.message || ''];
      });
      box.append(buildTable('iTunesValidationTable', ['Severity', 'Rule', 'Description'], rows, { className: 'itunes-errors-table', empty: 'No validation errors.' }));
    }
    const build = $('itunes-validation-continue');
    const ok = report.ok === true && violations.length === 0;
    build.disabled = !ok;
    build.title = ok ? 'Build the .itmsp package folder via /api/itunes/build' : 'Resolve the validation errors or choose another profile before building';
    const pre = $('itunes-build-result');
    pre.hidden = true;
    pre.textContent = '';
  }

  async function continueItunesMetadata(event) {
    if (event) event.preventDefault();
    hideBanner($('itunes-metadata-error'));
    const draft = collectItunesMetadata();
    const missing = [];
    if (!draft.package_name) missing.push('Package name');
    if (!draft.provider) missing.push('Provider name');
    if (!draft.locale) missing.push('Locale');
    if (!draft.primary_asset_name) missing.push('Primary Asset Name');
    if (!draft.asset_path) missing.push('Primary asset file');
    if (missing.length) {
      showBanner($('itunes-metadata-error'), `${missing.join(', ')} ${missing.length === 1 ? 'is' : 'are'} required.`);
      return;
    }
    view.itunesDraft = draft;
    closeDialog('itunes-metadata-dialog');
    populateItunesProfiles();
    $('itunes-validation-profile').value = String(draft.profile);
    openDialog('itunes-validation-dialog');
    await runItunesValidation();
  }

  async function buildItunesPackage() {
    const draft = view.itunesDraft;
    if (!draft) return;
    const button = $('itunes-validation-continue');
    // The validator accepts territory names such as "Worldwide (WW)"; the package
    // builder expects the two-letter code (or an empty value -> WW default).
    const territoryMatch = /\(([A-Za-z]{2})\)\s*$/.exec(draft.preview_territory || '');
    const territoryCode = territoryMatch ? territoryMatch[1].toUpperCase() : (draft.preview_territory || '').trim();
    const asset = {
      type: draft.asset_type === 'Preview' ? 'preview' : 'full',
      path: draft.asset_path,
      locale: draft.metadata_language,
    };
    if (territoryCode) asset.territory = territoryCode;
    const spec = {
      name: draft.package_name,
      provider: draft.provider,
      locale: draft.locale,
      timecode_format: draft.timecode_format,
      assets: [asset],
    };
    if (draft.title) spec.title = draft.title;
    if (draft.title_locale) spec.title_locale = draft.title_locale;
    if (draft.vendor_id) spec.vendor_id = draft.vendor_id;
    if (draft.out_dir) spec.out_dir = draft.out_dir;
    hideBanner($('itunes-validation-error'));
    button.disabled = true;
    button.textContent = 'Building…';
    try {
      const result = await postJson('/api/itunes/build', spec);
      view.itunesBuild = result;
      const pre = $('itunes-build-result');
      pre.hidden = false;
      const lines = [
        `Package built: ${result.package_dir || '(see result)'}`,
        `metadata.xml: ${result.metadata_xml ? `${String(result.metadata_xml).length} bytes` : 'not reported'}`,
      ];
      if (Array.isArray(result.files)) lines.push(`Files: ${result.files.length}`);
      if (Array.isArray(result.warnings) && result.warnings.length) {
        lines.push(`Warnings (${result.warnings.length}):`, ...result.warnings.map((w) => `- ${w}`));
      } else {
        lines.push('No warnings.');
      }
      pre.textContent = lines.join('\n');
      setStatus(`iTunes package built — ${result.package_dir || draft.package_name}`, 'ok');
    } catch (err) {
      showBanner($('itunes-validation-error'), err.message);
      setStatus(`iTunes build failed: ${err.message}`, 'error');
    } finally {
      button.textContent = 'Build Package';
      button.disabled = !(view.itunesReport && view.itunesReport.ok);
    }
  }

  function bindItunesDialogs() {
    const metaForm = $('itunes-metadata-form');
    if (metaForm) metaForm.addEventListener('submit', continueItunesMetadata);
    const metaCancel = $('itunes-metadata-cancel');
    if (metaCancel) metaCancel.addEventListener('click', () => closeDialog('itunes-metadata-dialog'));
    const valProfile = $('itunes-validation-profile');
    if (valProfile) {
      valProfile.addEventListener('change', () => {
        if (view.itunesDraft) view.itunesDraft.profile = Number(valProfile.value);
        runItunesValidation();
      });
    }
    const valRevalidate = $('itunes-validation-revalidate');
    if (valRevalidate) valRevalidate.addEventListener('click', runItunesValidation);
    const valCancel = $('itunes-validation-cancel');
    if (valCancel) valCancel.addEventListener('click', () => closeDialog('itunes-validation-dialog'));
    const valContinue = $('itunes-validation-continue');
    if (valContinue) valContinue.addEventListener('click', buildItunesPackage);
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
    bindSignalDialog();
    bindMetadataDialog();
    bindSupportDialog();
    bindItunesDialogs();
    bindConsole();
    bindHdr();
    renderWorkspace();
    applyScreen();
    refreshState();
    runHdr();
    window.setInterval(() => {
      if (!document.hidden) refreshState();
    }, POLL_MS);
    window.setInterval(() => {
      if (!document.hidden) checkGrowingFile();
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
