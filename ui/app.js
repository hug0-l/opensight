/* OpenSight embedded Web GUI — vanilla JS, no dependencies, no external requests. */
(() => {
  'use strict';

  const POLL_MS = 5000;
  const TABS = ['inspector', 'console', 'hdr'];
  const SEVERITIES = new Set(['info', 'warning', 'error']);
  const HIDDEN_ROWS = new Set(['kind', 'path', 'file name', 'format', 'analysis']);
  const MAX_COMMAND_CHARS = 4000;
  const HDR_CHANNELS = [
    { key: 'r', range: 'hdr-r-range', number: 'hdr-r' },
    { key: 'g', range: 'hdr-g-range', number: 'hdr-g' },
    { key: 'b', range: 'hdr-b-range', number: 'hdr-b' },
  ];

  const $ = (id) => document.getElementById(id);

  const view = {
    version: null,
    docSignature: '',
    history: [],
    historyIndex: 0,
    historyDraft: '',
    hdrSeq: 0,
    hdrTimer: 0,
  };

  /* ------------------------------------------------------------ helpers */

  function el(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined && text !== null) node.textContent = String(text);
    return node;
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

  function clamp01(n) {
    return Math.min(1, Math.max(0, n));
  }

  function prettyKey(key) {
    return key.charAt(0).toUpperCase() + key.slice(1);
  }

  /* --------------------------------------------------------- connection */

  function setConnection(status, label) {
    $('status-dot').className = `status-dot is-${status}`;
    $('conn-label').textContent = label;
    $('conn').dataset.status = status;
  }

  function setVersion(version) {
    if (!version || version === view.version) return;
    view.version = version;
    $('version-chip').textContent = `v${version}`;
    $('footer-version').textContent = version;
    document.title = `OpenSight ${version} — Media Inspector`;
  }

  async function refreshState() {
    try {
      const data = await fetchJson('/api/state');
      setConnection('online', 'API online');
      setVersion(data.version);
      const doc = data.document_open ? data.document : null;
      const analysis = data.document_open ? data.analysis : null;
      const signature = JSON.stringify([doc, analysis]);
      if (signature !== view.docSignature) {
        view.docSignature = signature;
        renderDocument(doc, analysis);
      }
    } catch (_) {
      setConnection('offline', 'API offline');
    }
  }

  /* ---------------------------------------------------------- inspector */

  function renderDocument(doc, analysis) {
    const empty = $('inspector-empty');
    const result = $('inspector-result');
    if (!doc) {
      result.hidden = true;
      empty.hidden = false;
      return;
    }
    empty.hidden = true;
    result.hidden = false;

    $('doc-format').textContent = doc.format ? String(doc.format) : 'MEDIA';
    $('doc-name').textContent = doc['file name'] || doc.path || 'Untitled';
    $('doc-path').textContent = doc.path || '';
    $('card-container-tag').textContent = doc.kind || 'properties';

    const pathInput = $('inspect-path');
    if (doc.path && document.activeElement !== pathInput) {
      pathInput.value = doc.path;
    }

    renderStats(doc);
    renderContainerRows(doc);
    renderFindings(analysis);
  }

  function renderStats(doc) {
    const stats = $('doc-stats');
    stats.replaceChildren();
    const add = (label, value, sub) => {
      const card = el('div', 'stat');
      card.append(el('div', 'stat-label', label), el('div', 'stat-value', value));
      if (sub) card.append(el('div', 'stat-sub', sub));
      stats.append(card);
    };

    if (isFiniteNumber(doc['estimated duration'])) {
      add('Duration', formatDuration(doc['estimated duration']), `${doc['estimated duration']} ms`);
    }
    if (isFiniteNumber(doc.size)) {
      add('Size', formatBytes(doc.size), `${doc.size} bytes`);
    }
    if (typeof doc['major brand'] === 'string') {
      add('Brand', doc['major brand']);
    } else if (typeof doc['doc type'] === 'string') {
      add('Doc type', doc['doc type']);
    }
    if (isFiniteNumber(doc.width) && isFiniteNumber(doc.height)) {
      add('Dimensions', `${doc.width} × ${doc.height}`);
    }
    const trackKeys = ['video track count', 'audio track count', 'subtitle track count'];
    if (trackKeys.some((key) => isFiniteNumber(doc[key]))) {
      add('Video tracks', isFiniteNumber(doc['video track count']) ? doc['video track count'] : '—');
      add('Audio tracks', isFiniteNumber(doc['audio track count']) ? doc['audio track count'] : '—');
      add('Subtitle tracks', isFiniteNumber(doc['subtitle track count']) ? doc['subtitle track count'] : '—');
    }
  }

  function appendValue(parent, value) {
    if (Array.isArray(value)) {
      if (value.length === 0) {
        parent.append(el('span', 'muted', '—'));
        return;
      }
      const wrap = el('span', 'value-chips');
      for (const item of value) {
        const text = item !== null && typeof item === 'object' ? JSON.stringify(item) : String(item);
        wrap.append(el('span', 'value-chip', text));
      }
      parent.append(wrap);
    } else if (value === null || value === undefined) {
      parent.append(el('span', 'muted', '—'));
    } else if (typeof value === 'boolean') {
      parent.append(document.createTextNode(value ? 'yes' : 'no'));
    } else if (typeof value === 'object') {
      parent.append(document.createTextNode(JSON.stringify(value)));
    } else {
      parent.append(document.createTextNode(String(value)));
    }
  }

  function renderContainerRows(doc) {
    const dl = $('container-rows');
    dl.replaceChildren();
    let count = 0;
    for (const [key, value] of Object.entries(doc)) {
      if (HIDDEN_ROWS.has(key)) continue;
      let display = value;
      if (key === 'estimated duration' && isFiniteNumber(value)) {
        display = `${formatDuration(value)}  (${value} ms)`;
      } else if (key === 'size' && isFiniteNumber(value)) {
        display = `${formatBytes(value)}  (${value} bytes)`;
      }
      const dd = el('dd');
      appendValue(dd, display);
      dl.append(el('dt', null, prettyKey(key)), dd);
      count += 1;
    }
    if (count === 0) {
      const dd = el('dd', 'muted', 'No container properties reported.');
      dl.append(el('dt', null, 'Properties'), dd);
    }
  }

  function renderFindings(analysis) {
    const list = $('findings-list');
    const count = $('findings-count');
    list.replaceChildren();
    const findings = analysis && Array.isArray(analysis.findings) ? analysis.findings : null;
    if (!findings) {
      count.textContent = '—';
      list.append(el('li', 'findings-empty', 'Analysis has not run for this document.'));
      return;
    }
    count.textContent = String(findings.length);
    if (findings.length === 0) {
      list.append(el('li', 'findings-empty', 'No findings — the v1 providers reported nothing.'));
      return;
    }
    for (const finding of findings) {
      const severity = SEVERITIES.has(finding.severity) ? finding.severity : 'info';
      const item = el('li', `finding finding-${severity}`);
      const head = el('div', 'finding-head');
      head.append(
        el('span', `sev sev-${severity}`, severity),
        el('span', 'finding-id', finding.id || 'finding')
      );
      item.append(head, el('p', 'finding-msg', finding.message || ''));
      list.append(item);
    }
  }

  function initInspector() {
    const form = $('inspect-form');
    const input = $('inspect-path');
    const button = $('inspect-btn');
    const errorBox = $('inspect-error');

    form.addEventListener('submit', async (event) => {
      event.preventDefault();
      const path = input.value.trim();
      hideBanner(errorBox);
      if (!path) {
        showBanner(errorBox, 'Enter a local file path first.');
        input.focus();
        return;
      }
      const original = button.textContent;
      button.disabled = true;
      button.textContent = 'Inspecting…';
      try {
        const payload = await fetchJson('/api/inspect', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ path }),
        });
        const analysis = payload.analysis || null;
        const doc = Object.assign({}, payload);
        delete doc.analysis;
        view.docSignature = JSON.stringify([doc, analysis]);
        renderDocument(doc, analysis);
        setConnection('online', 'API online');
      } catch (err) {
        showBanner(errorBox, err.message);
        if (err.status === undefined) setConnection('offline', 'API offline');
      } finally {
        button.disabled = false;
        button.textContent = original;
      }
    });
  }

  /* ------------------------------------------------------------- console */

  function initConsole() {
    const log = $('console-log');
    const form = $('console-form');
    const input = $('console-input');

    const scrollLog = () => {
      log.scrollTop = log.scrollHeight;
    };

    const appendSystem = (text) => {
      log.append(el('div', 'log-system', text));
      scrollLog();
    };

    const appendExchange = (command, replies, errorMessage) => {
      const stamp = new Date().toLocaleTimeString([], { hour12: false });
      const entry = el('div', 'log-entry');
      const cmdLine = el('div', 'log-cmd');
      cmdLine.append(
        el('span', 'log-time', stamp),
        el('span', 'log-prompt', '›'),
        el('span', 'log-cmd-text', command)
      );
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
      scrollLog();
    };

    const sendCommand = async (raw) => {
      const command = String(raw || '').trim();
      if (!command) return;
      if (command.length > MAX_COMMAND_CHARS) {
        appendExchange(`${command.slice(0, 48)}…`, null, `Command is too long (${MAX_COMMAND_CHARS} characters max).`);
        return;
      }
      try {
        const data = await fetchJson('/api/command', {
          method: 'POST',
          headers: { 'Content-Type': 'application/json' },
          body: JSON.stringify({ command }),
        });
        appendExchange(command, data.replies || []);
        setConnection('online', 'API online');
        setVersion(data.version || view.version);
        // Engine commands can open (`start server …`) or close (`close window`) a document.
        refreshState();
      } catch (err) {
        appendExchange(command, null, err.message);
        if (err.status === undefined) setConnection('offline', 'API offline');
      }
    };

    form.addEventListener('submit', (event) => {
      event.preventDefault();
      const value = input.value.trim();
      if (!value) return;
      if (view.history[view.history.length - 1] !== value) view.history.push(value);
      view.historyIndex = view.history.length;
      view.historyDraft = '';
      input.value = '';
      sendCommand(value);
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
        input.value = view.historyIndex === view.history.length
          ? view.historyDraft
          : view.history[view.historyIndex];
        event.preventDefault();
      }
    });

    for (const chip of document.querySelectorAll('#console-quick .chip')) {
      chip.addEventListener('click', () => {
        const command = chip.dataset.cmd || chip.textContent;
        input.value = command;
        sendCommand(command);
      });
    }

    $('console-clear').addEventListener('click', () => {
      log.replaceChildren();
      appendSystem('Transcript cleared. Engine console ready.');
      input.focus();
    });

    appendSystem('Engine console ready. Try “version”, inspect a file, then “inspect container”.');
  }

  /* ----------------------------------------------------------------- HDR */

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
    // f32 config fields arrive widened to f64 (e.g. 1.2000000476837158); trim the noise.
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

  function initHdr() {
    const statusEl = $('hdr-status');
    const errorBox = $('hdr-error');

    const runHdr = async () => {
      window.clearTimeout(view.hdrTimer);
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
    };

    const scheduleHdr = () => {
      window.clearTimeout(view.hdrTimer);
      view.hdrTimer = window.setTimeout(runHdr, 140);
    };
    view.runHdr = runHdr;
    view.scheduleHdr = scheduleHdr;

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

    $('hdr-run').addEventListener('click', () => {
      runHdr();
    });

    // Paint the input swatch immediately so it is never blank while offline.
    const initial = readHdrInput();
    if (initial.rgb) {
      $('hdr-swatch-in').style.backgroundColor = rgbCss(initial.rgb, 255);
      $('hdr-in-hex').textContent = rgbHex(initial.rgb, 255);
    }
  }

  /* ----------------------------------------------------------------- tabs */

  function activateTab(name, updateHash) {
    const target = TABS.includes(name) ? name : 'inspector';
    for (const tab of TABS) {
      const active = tab === target;
      const button = $(`tab-${tab}`);
      const panel = $(`panel-${tab}`);
      button.classList.toggle('is-active', active);
      button.setAttribute('aria-selected', active ? 'true' : 'false');
      button.tabIndex = active ? 0 : -1;
      panel.hidden = !active;
      panel.classList.toggle('is-active', active);
    }
    if (updateHash) {
      window.history.replaceState(null, '', `#${target}`);
    }
    if (target === 'hdr' && view.scheduleHdr) view.scheduleHdr();
    if (target === 'console' && updateHash) $('console-input').focus({ preventScroll: true });
  }

  function initTabs() {
    for (const tab of TABS) {
      const button = $(`tab-${tab}`);
      button.addEventListener('click', () => activateTab(tab, true));
      button.addEventListener('keydown', (event) => {
        if (!['ArrowRight', 'ArrowLeft', 'Home', 'End'].includes(event.key)) return;
        event.preventDefault();
        const index = TABS.indexOf(tab);
        let next = index;
        if (event.key === 'ArrowRight') next = (index + 1) % TABS.length;
        else if (event.key === 'ArrowLeft') next = (index + TABS.length - 1) % TABS.length;
        else if (event.key === 'Home') next = 0;
        else if (event.key === 'End') next = TABS.length - 1;
        activateTab(TABS[next], true);
        $(`tab-${TABS[next]}`).focus();
      });
    }
    const fromHash = window.location.hash.replace('#', '');
    activateTab(TABS.includes(fromHash) ? fromHash : 'inspector', false);
  }

  /* ----------------------------------------------------------------- init */

  function init() {
    initTabs();
    initInspector();
    initConsole();
    initHdr();

    refreshState();
    if (view.runHdr) view.runHdr();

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
