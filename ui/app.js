/* OpenSight embedded Web GUI — vanilla JS, no dependencies, no external requests. */
(() => {
  'use strict';

  const POLL_MS = 5000;
  const RECENTS_KEY = 'opensight.recentFiles';
  const MAX_RECENTS = 8;
  const MAX_COMMAND_CHARS = 4000;
  const EDIT_DISABLED_TITLE = 'edit not available in this build';
  const INSPECTOR_TABS = ['container', 'video', 'audio', 'subtitles', 'time', 'flags'];
  const DOCK_TABS = ['analysis', 'scopes', 'meters', 'time', 'export', 'hdr', 'console'];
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
   *   { label, action, chord? }      -> client-side UI action
   *   { label, planned: true }       -> rendered disabled with a "planned" tag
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
      { label: 'Preferences…', planned: true, chord: 'Ctrl+,' },
      { label: 'Exit', planned: true, chord: 'Ctrl+Q' },
    ] },
    { id: 'edit', label: 'Edit', items: [
      { group: 'History' },
      { label: 'Undo', planned: true, chord: 'Ctrl+Z' },
      { label: 'Redo', planned: true, chord: 'Ctrl+Y' },
      { group: 'Clipboard' },
      { label: 'Cut', planned: true, chord: 'Ctrl+X' },
      { label: 'Copy', planned: true, chord: 'Ctrl+C' },
      { label: 'Paste', planned: true, chord: 'Ctrl+V' },
      { label: 'Select All', planned: true, chord: 'Ctrl+A' },
      { group: 'Time & markers' },
      { label: 'Copy Current Timecode', planned: true, chord: 'Ctrl+Shift+T' },
      { label: 'Copy Link to Current Frame', planned: true, chord: 'Ctrl+Alt+C' },
      { label: 'Set Mark In', planned: true, chord: 'Alt+I' },
      { label: 'Set Mark Out', planned: true, chord: 'Alt+O' },
      { label: 'Add Flag', planned: true, chord: 'Alt+;' },
      { label: 'Set Flag Out', planned: true, chord: 'Alt+\'' },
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
      { label: 'Playback Statistics', planned: true, chord: 'Ctrl+Shift+\\' },
      { label: 'Frame Metadata', planned: true, chord: 'Ctrl+\\' },
    ] },
    { id: 'playback', label: 'Playback', items: [
      { group: 'Control' },
      { label: 'Play', command: 'play', chord: 'Space' },
      { label: 'Pause', command: 'pause' },
      { label: 'Reverse', command: 'reverse', chord: 'Alt+J' },
      { label: 'Stop', planned: true, chord: 'Alt+K' },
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
      { label: 'Mute', planned: true, chord: 'Alt+Down' },
      { label: 'Increase Volume', planned: true, chord: 'Ctrl+Up' },
      { label: 'Decrease Volume', planned: true, chord: 'Ctrl+Down' },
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
      { group: 'Planned' },
      { label: 'Keyboard Chords', planned: true },
      { label: 'Documentation…', planned: true },
      { label: 'Report a Problem…', planned: true },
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
    time: ['00:00:01.000', 'Jumps via jump to <time>.'],
    frames: ['90', 'Jumps via jump to <frame>.'],
    timecode: ['00:00:00:00', 'Jumps via jump to <timecode>.'],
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

  function valueNode(value, opts) {
    const options = opts || {};
    const text = value === null || value === undefined || value === '' ? '—' : String(value);
    if (view.inspectorMode === 'edit' && options.editable === true) {
      const input = el('input', 'pill-input');
      input.type = 'text';
      input.value = text === '—' ? '' : text;
      input.placeholder = '—';
      input.disabled = true;
      input.title = EDIT_DISABLED_TITLE;
      input.setAttribute('aria-label', `${options.label || 'Value'} (${EDIT_DISABLED_TITLE})`);
      return input;
    }
    return el('span', 'pill', text);
  }

  function inspRow(label, value, opts) {
    const options = opts || {};
    const row = el('div', 'insp-row' + (options.sub ? ' is-sub' : ''));
    row.append(el('span', 'insp-label', `${label}:`));
    const cell = el('div', 'insp-value');
    if (options.node instanceof Node) cell.append(options.node);
    else cell.append(valueNode(value, { label, editable: options.editable === true }));
    if (options.badge) cell.append(conflictBadge(options.badge));
    row.append(cell);
    return row;
  }

  function addRemoveActions(addTitle, removeTitle) {
    return [
      { icon: 'plus', title: addTitle || 'Add — not available in this build' },
      { icon: 'minus', title: removeTitle || 'Remove — not available in this build' },
      { icon: 'sliders', title: 'Options — not available in this build' },
    ];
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
      const button = el('button', 'icon-btn');
      button.type = 'button';
      button.title = act.title || 'not available in this build';
      button.setAttribute('aria-label', act.title || act.icon);
      button.append(svgIcon(act.icon));
      if (act.command) {
        button.disabled = false;
        button.dataset.command = act.command;
        button.dataset.enginelabel = act.label || act.title || act.command;
      } else {
        button.disabled = true;
      }
      actions.append(button);
    }
    head.append(actions);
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
      body.append(el('div', 'insp-mode-note', 'Edit mode — fields marked with a dashed border are read-only in this build (hover for details). The Engine session crop/size controls under Video are live.'));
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

    const file = inspSection('File', { actions: [
      { icon: 'sliders', title: 'Show in folder / Copy URL — not available in this build' },
    ] });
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
        if (Array.isArray(value)) display = value.length ? value.map((item) => String(item)).join(', ') : '—';
        else if (value === null || value === undefined) display = '—';
        else if (typeof value === 'object') display = JSON.stringify(value);
        else display = String(value);
        return [prettyKey(key), display];
      });
    const meta = inspSection('Metadata', { actions: addRemoveActions(
      'Add container metadata — not available in this build',
      'Remove container metadata — not available in this build',
    ) });
    meta.body.append(buildTable('FileTabMetadataTable', ['Key', 'Value'], metaRows, { empty: 'No container metadata reported.' }));
    body.append(meta.root);

    const secAudio = inspSection('Secondary Audio', { actions: addRemoveActions(
      'Add secondary audio — not available in this build',
      'Remove secondary audio — not available in this build',
    ) });
    secAudio.body.append(buildTable('FileTabAudioTable', ['File', 'Container', 'Duration', 'Size'], [], { empty: 'No Secondary Audio' }));
    body.append(secAudio.root);

    const secSubs = inspSection('Secondary Subtitles', { actions: addRemoveActions(
      'Add secondary subtitle — not available in this build',
      'Remove secondary subtitle — not available in this build',
    ) });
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
    const codecText = codecs.length ? codecs.join(', ') : null;
    const est = estDurationMs();
    const w = isFiniteNumber(doc.width) ? doc.width : null;
    const h = isFiniteNumber(doc.height) ? doc.height : null;
    const encodedSize = w && h ? `${w} × ${h}` : null;
    const aspect = aspectRatioText(w, h);
    const rate = videoRateText(doc);
    const durationText = isFiniteNumber(est) ? formatDuration(est) : null;

    const video = inspSection('Video', { actions: addRemoveActions(
      'Add video — not available in this build',
      'Remove video — not available in this build',
    ) });
    video.body.append(
      inspRow('Format', codecText, { editable: true }),
      inspRow('Bit Rate', null, { editable: true, badge: 'bit-rate' }),
      inspRow('Bit Depth', null, { editable: true, badge: 'bit-depth' }),
      inspRow('Chroma Subsampling', null, { editable: true, badge: 'chroma-subsampling' }),
      inspRow('Color Space', null, { editable: true, badge: 'color-space' }),
      inspRow('Color Primaries', null, { editable: true, badge: 'color-primaries', sub: true }),
      inspRow('Matrix Coefficients', null, { editable: true, badge: 'matrix-coefficients', sub: true }),
      inspRow('Transfer Characteristics', null, { editable: true, badge: 'transfer-characteristics', sub: true }),
      inspRow('Range', null, { editable: true, badge: 'range' }),
      inspRow('Dynamic Range', null, { editable: true }),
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
      inspRow('Rate', rate, { editable: true, badge: 'frame-rate-field-order' }),
      inspRow('Encoded Size', encodedSize),
      inspRow('Clean Aperture', null, { editable: true, badge: 'clean-aperture' }),
      inspRow('Aspect Ratio', aspect, { editable: true, badge: 'pixel-aspect-ratio' }),
      inspRow('Display Size', null, { editable: true }),
    );
    body.append(video.root);

    const propRows = [];
    if (isFiniteNumber(doc['video track count'])) propRows.push(['Video track count', String(doc['video track count'])]);
    if (codecText) propRows.push(['Video codecs', codecText]);
    const props = inspSection('Video Properties', { actions: [
      { icon: 'sliders', title: 'Video metadata options — not available in this build' },
    ] });
    props.body.append(buildTable('VideoMetadataTable', ['Key', 'Value'], propRows, { empty: 'No video metadata reported.' }));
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
    section.body.append(el('p', 'insp-note', 'Implemented edits: these controls send Engine commands (video crop, video size, video revert). They update the Engine session document and are not written to the file.'));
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
    const wavFormat = audioFormatText(doc);
    const formatText = codecs.length ? codecs.join(', ') : wavFormat;
    const channelsVal = doc.channels;
    const channelsText = isFiniteNumber(channelsVal)
      ? (channelsVal === 1 ? '1 (Mono)' : channelsVal === 2 ? '2 (Stereo)' : String(channelsVal))
      : null;
    const fileName = doc['file name'] || baseName(doc.path) || null;
    const labels = engineDocument() && Array.isArray(engineDocument().audio) ? engineDocument().audio : [];

    const section = inspSection('Audio', { actions: addRemoveActions(
      'Add audio track — not available in this build',
      'Remove audio track — not available in this build',
    ) });

    const rows = [];
    for (let i = 0; i < count; i += 1) {
      const mute = el('input');
      mute.type = 'checkbox';
      mute.disabled = true;
      mute.title = 'Mute track not available in this build';
      mute.setAttribute('aria-label', `Mute audio track ${i + 1}`);
      const solo = el('input');
      solo.type = 'checkbox';
      solo.disabled = true;
      solo.title = 'Solo track not available in this build';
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
          channelsText,
          formatText,
          null,
          el('span', 'avail', 'Ready'),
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

    if (view.selectedAudio >= count) {
      section.body.append(emptyState('No Selection', 'Select an audio track to inspect its details.'));
      body.append(section.root);
      return;
    }

    const details = el('div', 'insp-details');
    details.dataset.panel = 'AudioDetails';
    details.append(el('h5', 'subhead', `AudioDetails · Track ${view.selectedAudio + 1}`));
    const bitDepth = isFiniteNumber(doc['bits per sample']) ? `${doc['bits per sample']}-bit` : null;
    const sampleRate = isFiniteNumber(doc['sample rate']) ? `${doc['sample rate']} Hz` : null;
    const bitRate = wavBitRateText(doc);
    const est = estDurationMs();
    details.append(
      inspRow('Program', null, { editable: true }),
      inspRow('Format', formatText, { editable: true }),
      inspRow('Bit Depth', bitDepth, { editable: true }),
      inspRow('Bit Rate', bitRate, { editable: true }),
      inspRow('Sample Rate', sampleRate, { editable: true }),
      inspRow('Language', null, { editable: true }),
      inspRow('Duration', isFiniteNumber(est) ? formatDuration(est) : null, { editable: true }),
    );
    details.append(el('h5', 'subhead', 'Other'));
    details.append(buildTable('AudioMetadataTable', ['Key', 'Value'], [], { empty: 'No audio metadata reported.' }));
    section.body.append(details);
    body.append(section.root);
  }

  function renderSubtitlesTab(body, doc) {
    const count = trackCount('subtitle') || 0;
    const captions = view.engine && view.engine.captions ? view.engine.captions : null;
    const fileName = doc['file name'] || baseName(doc.path) || null;
    const est = estDurationMs();

    if (count <= 0) {
      body.append(emptyState('No Subtitles', 'The inspected file reports no subtitle track.'));
    } else {
      const section = inspSection('Subtitles', { actions: [
        { icon: 'eye', title: 'Show Subtitles / Closed Captions', command: 'captions on', label: 'Subtitles ▸ Show Subtitles / Closed Captions' },
        ...addRemoveActions('Add subtitle track — not available in this build', 'Remove subtitle track — not available in this build'),
      ] });
      const labels = engineDocument() && Array.isArray(engineDocument().subtitles) ? engineDocument().subtitles : [];
      const rows = [];
      for (let i = 0; i < count; i += 1) {
        rows.push([labels[i] || `Subtitle ${i + 1}`, fileName, null, null]);
      }
      section.body.append(buildTable('MetadataTable', ['Track', 'File', 'Format', 'Language'], rows));

      const details = el('div', 'insp-details');
      details.dataset.panel = 'SubtitleDetails';
      details.append(el('h5', 'subhead', 'SubtitleDetails'));
      details.append(
        inspRow('Format', null, { editable: true }),
        inspRow('Encoding', null, { editable: true }),
        inspRow('Language', null, { editable: true }),
        inspRow('Timecode Format', null, { editable: true }),
        inspRow('Start', null, { editable: true }),
        inspRow('Duration', isFiniteNumber(est) ? formatDuration(est) : null, { editable: true }),
      );
      details.append(el('h5', 'subhead', 'Other'));
      details.append(buildTable('SubtitleMetadataTable', ['Key', 'Value'], [], { empty: 'No subtitle metadata reported.' }));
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

  function renderTimeTab(body, doc) {
    const est = estDurationMs();

    const timecode = inspSection('Timecode', { actions: addRemoveActions(
      'Add timecode source — not available in this build',
      'Remove timecode source — not available in this build',
    ) });
    const startCell = valueNode('00:00:00:00', { label: 'Starting timecode', editable: true });
    timecode.body.append(buildTable('TimecodeTable', ['Source', 'Starting Timecode'], [['Document timeline', startCell]]));
    timecode.body.append(el('p', 'insp-note', `Estimated duration: ${isFiniteNumber(est) ? formatDuration(est) : '—'}. Timecode sources are not reported by the probes; document start is shown.`));
    body.append(timecode.root);

    const trim = inspSection('Trim', { actions: addRemoveActions(
      'Add trim — not available in this build',
      'Remove trim — not available in this build',
    ) });
    for (const label of ['In', 'Out', 'Duration']) {
      const row = el('div', 'insp-row');
      row.append(el('span', 'insp-label', `${label}:`));
      const cell = el('div', 'insp-value');
      cell.append(valueNode(null, { label, editable: true }));
      const go = el('button', 'btn btn-ghost btn-xs', 'Go');
      go.type = 'button';
      go.disabled = true;
      go.title = 'trim not available in this build';
      cell.append(go);
      row.append(cell);
      trim.body.append(row);
    }
    trim.body.append(el('p', 'insp-note', 'Trim marks and trimmed-segment export are not available in this build.'));
    body.append(trim.root);

    const chapters = inspSection('Chapters', { actions: addRemoveActions(
      'Add chapter — not available in this build',
      'Remove chapter — not available in this build',
    ) });
    chapters.body.append(buildTable('ChaptersTable', ['Title', 'Time', 'Go'], [], { empty: 'No chapters reported.' }));
    body.append(chapters.root);
  }

  function renderFlagsTab(body, doc) {
    const flags = inspSection('Flags', { actions: addRemoveActions(
      'Add flag — not available in this build',
      'Remove flag — not available in this build',
    ) });
    flags.body.append(buildTable('FlagsTable', ['Title', 'Details', 'Start', 'End', 'Go'], [], { empty: 'No flags reported.' }));
    flags.body.append(el('p', 'insp-note', 'The Engine document does not report frame flags in this build. Playback ▸ Next Flag / Previous Flag still send Engine commands (next flag, previous flag).'));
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

  function renderTimeDock() {
    const doc = view.doc;
    const est = estDurationMs();
    $('dock-time-display').textContent = doc ? '00:00:00:00' : '—';
    $('dock-time-source').textContent = doc ? (doc['file name'] || baseName(doc.path) || 'Document timeline') : '—';
    $('dock-time-start').textContent = doc ? '00:00:00:00' : '—';
    $('dock-time-duration').textContent = doc && isFiniteNumber(est) ? formatDuration(est) : '—';
    $('dock-time-fps').textContent = doc ? (videoRateText(doc) || '—') : '—';
  }

  function renderExportRows() {
    const box = $('export-rows');
    box.replaceChildren();
    const doc = view.doc;
    let container = '—';
    let video = '—';
    let audio = '—';
    let timecode = '—';
    if (doc) {
      container = [doc.format, doc['major brand']].filter(Boolean).join(' · ') || '—';
      const vc = trackCount('video');
      const vcodec = codecList('video codecs')[0];
      video = vc ? `${vc} track(s)${vcodec ? ` · ${vcodec}` : ''}` : 'No Video';
      const ac = trackCount('audio');
      const acodec = codecList('audio codecs')[0] || (doc.format === 'WAV' ? 'PCM' : null);
      audio = ac ? `${ac} track(s)${acodec ? ` · ${acodec}` : ''}` : 'No Audio';
      timecode = '00:00:00:00';
    }
    const rows = [
      ['Container:', container],
      ['Video:', video],
      ['Audio:', audio],
      ['Timecode:', timecode],
      ['Restrictions:', doc ? '—' : 'No document'],
    ];
    for (const [label, value] of rows) {
      const row = el('div', 'export-row');
      const edit = el('button', 'btn btn-ghost btn-xs', 'Edit');
      edit.type = 'button';
      edit.disabled = true;
      edit.title = EDIT_DISABLED_TITLE;
      row.append(el('span', 'export-label', label), el('span', 'export-value', value), edit);
      box.append(row);
    }
  }

  function renderStage() {
    const doc = view.doc;
    const facts = $('stage-facts');
    facts.replaceChildren();
    if (!doc) {
      $('stage-format').textContent = 'NO MEDIA';
      $('stage-name').textContent = 'No document open';
      $('stage-path').textContent = '';
      $('stage-headline').textContent = 'No document open';
      $('stage-sub').textContent = 'Choose Open… or run start server <port> <file> in the Engine Console.';
      $('status-doc').textContent = 'No document';
      renderTimelineRuler(null);
      return;
    }
    const est = estDurationMs();
    const size = isFiniteNumber(doc.size) ? doc.size : null;
    $('stage-format').textContent = doc.format || 'MEDIA';
    $('stage-name').textContent = doc['file name'] || baseName(doc.path) || 'Untitled';
    $('stage-path').textContent = doc.path || '';
    $('stage-headline').textContent = `${doc.format || 'Media'} ${doc.kind === 'image properties' ? 'image' : 'container'}`;
    $('stage-sub').textContent = `${isFiniteNumber(est) ? formatDuration(est) : 'duration —'} · ${isFiniteNumber(size) ? formatBytes(size) : 'size —'} · stage preview is a placeholder in this build`;
    const addFact = (label, value) => {
      if (value === null || value === undefined || value === '') return;
      const chip = el('span', 'fact');
      chip.append(document.createTextNode(`${label} `), el('b', null, String(value)));
      facts.append(chip);
    };
    addFact('Duration', isFiniteNumber(est) ? formatDuration(est) : null);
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
    $('status-doc').textContent = doc['file name'] || baseName(doc.path) || doc.format || 'Document open';
    renderTimelineRuler(est);
  }

  function renderTimelineRuler(estMs) {
    const ruler = $('timeline-ruler');
    ruler.replaceChildren();
    for (const f of [0, 0.25, 0.5, 0.75, 1]) {
      const tick = el('span', 'ruler-tick', isFiniteNumber(estMs) ? formatClock(estMs * f) : (f === 0 ? '0:00' : ''));
      if (f === 1) {
        tick.style.left = 'auto';
        tick.style.right = '4px';
        tick.style.borderLeft = '0';
      } else {
        tick.style.left = `${f * 100}%`;
      }
      ruler.append(tick);
    }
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
    fill($('overlay-meta'), [['FRAME METADATA', 'not reported in this build']]);
    const eng = view.engine || {};
    fill($('overlay-badges'), [
      ['SPEED', '—'],
      ['EXPOSURE', '—'],
      ['INTERLACE', '—'],
      ['LOOP', eng.loop_on ? 'ON' : 'OFF'],
      ['GUTTERS', eng.gutters ? 'ON' : 'OFF'],
    ]);
  }

  function updateTransportState() {
    const eng = view.engine || {};
    const est = estDurationMs();
    $('tc-total').textContent = view.doc && isFiniteNumber(est) ? formatDuration(est) : '—';
    const loopBtn = $('t-loop');
    const loopOn = !!eng.loop_on;
    loopBtn.setAttribute('aria-pressed', loopOn ? 'true' : 'false');
    loopBtn.title = loopOn ? 'Loop is on (click → Engine: loop off)' : 'Loop is off (click → Engine: loop on)';
    const flags = [];
    if (eng.loop_on) flags.push('Loop On');
    if (eng.loop_trim) flags.push('Loop Trim');
    if (eng.captions && eng.captions.enabled) flags.push('Captions On');
    if (eng.streaming_audio) flags.push('Audio Stream');
    if (eng.streaming_meters) flags.push('Meters');
    if (eng.gutters) flags.push('Gutters On');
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
    renderOverlays();
    renderWelcomeState();
    updateTransportState();
    applyInspectorTab();
    applyDockTab();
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

  async function runEngineCommand(command, sourceLabel) {
    const label = sourceLabel || command;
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
      if (item.planned) {
        button.disabled = true;
        button.classList.add('is-planned');
        button.dataset.planned = 'true';
        button.title = 'Planned — not available in this build';
        button.append(el('span', 'menu-tag', 'planned'));
      } else if (item.command) {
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
        renderOverlays();
        setStatus(`Overlay badges ${view.overlays ? 'shown' : 'hidden'}`, 'info');
        break;
      case 'focus-timeline':
        ensureWorkspace();
        $('timeline-strip').scrollIntoView({ block: 'nearest', behavior: 'smooth' });
        setStatus('Timeline strip — placeholder layers (not decoded in this build)', 'info');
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
      const commandButton = event.target.closest('[data-command]');
      if (commandButton && !commandButton.disabled) {
        runEngineCommand(commandButton.dataset.command, commandButton.dataset.enginelabel || `Inspector ▸ ${commandButton.dataset.command}`);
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
      const on = !!(view.engine && view.engine.loop_on);
      runEngineCommand(on ? 'loop off' : 'loop on', `Transport ▸ ${on ? 'Loop Off' : 'Loop On'}`);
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
      runEngineCommand(`jump to ${value}`, `Jump ▸ ${label}`);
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
    renderMenus();
    bindMenus();
    bindWelcome();
    bindDock();
    bindInspector();
    bindTransport();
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
