// The architecture map: draws data.json (written by build.py) as nested boxes that open as you
// zoom in. Layout by ELK in a worker; drawing in SVG; no other library.
{
'use strict';

// ---------------------------------------------------------------------------------------------
// Small helpers

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const esc = s => String(s ?? '').replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
const SVG = 'http://www.w3.org/2000/svg';
const el = (tag, attrs = {}, parent) => {
  const e = document.createElementNS(SVG, tag);
  for (const k in attrs) e.setAttribute(k, attrs[k]);
  if (parent) parent.appendChild(e);
  return e;
};
const store = {
  get(k, d) { try { const v = localStorage.getItem('archmap.' + k); return v == null ? d : JSON.parse(v); } catch { return d; } },
  set(k, v) { try { localStorage.setItem('archmap.' + k, JSON.stringify(v)); } catch { /* not kept */ } },
};
const reduceMotion = matchMedia('(prefers-reduced-motion: reduce)').matches;
const TYPE_KINDS = new Set(['struct', 'enum', 'trait', 'alias', 'union']);
const KIND_WORD = { struct: 'struct', enum: 'enum', trait: 'trait', alias: 'type', union: 'union', fn: 'fn', const: 'const', static: 'static', macro: 'macro', impl: 'impl', module: 'mod', target: 'target', external: 'extern' };
const SEV = ['error', 'warning', 'info'];

const canvasCtx = document.createElement('canvas').getContext('2d');
const widthCache = new Map();
function measure(text, size = 13, weight = 400, mono = false) {
  const key = `${size}|${weight}|${mono}|${text}`;
  let w = widthCache.get(key);
  if (w === undefined) {
    canvasCtx.font = `${weight} ${size}px ${mono ? '"Overpass Mono", ui-monospace, monospace' : 'Overpass, system-ui, sans-serif'}`;
    w = canvasCtx.measureText(text).width;
    widthCache.set(key, w);
  }
  return w;
}
const clip = (s, n) => (s.length > n ? s.slice(0, n - 1) + '…' : s);

// ---------------------------------------------------------------------------------------------
// Data and indexes

let D;
const N = new Map(); // display node id -> node
let roots = [];
let items;
const itemIndex = new Map();
let itemNode = []; // item index -> display node id it is drawn in
let itemBoundary = []; // item index -> boundary model node id
let extNode = []; // external index -> display node id
const ifaces = new Map();
const membersOf = new Map(); // item index -> member item indexes
const refsOut = new Map();
const refsIn = new Map();
const memberStatus = new Map(); // item id -> spec status
const changed = new Map(); // item id -> change
const findingsOf = new Map(); // display node id -> findings

async function load() {
  if (window.ARCHITECTURE_DATA) return window.ARCHITECTURE_DATA;
  const response = await fetch('data.json');
  if (!response.ok) throw new Error('data.json: ' + response.status);
  const reader = response.body.getReader();
  const chunks = [];
  let received = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    chunks.push(value);
    received += value.length;
    $('#stamp').textContent = `Loading… ${(received / 1e6).toFixed(1)} MB`;
  }
  return JSON.parse(new TextDecoder().decode(await new Blob(chunks).arrayBuffer()));
}

function buildIndexes() {
  items = D.items;
  items.forEach((it, i) => { it.idx = i; itemIndex.set(it.id, i); });
  for (const n of D.nodes) N.set(n.id, { ...n, children: [], model: !n.id.startsWith('code:') && !n.id.startsWith('x:') });
  for (const n of N.values()) {
    const parent = n.parent && N.get(n.parent);
    if (parent) parent.children.push(n); else { n.parent = null; roots.push(n); }
  }
  const depth = (n, d) => { n.depth = d; n.children.forEach(c => depth(c, d + 1)); };
  roots.forEach(r => depth(r, 0));
  for (const n of N.values()) if (!n.model) {
    n.children.sort((a, b) => (a.kind === 'module') - (b.kind === 'module') || orderKey(a) - orderKey(b));
  }
  // Each item: the node it is drawn in.
  itemNode = items.map(it => {
    let j = it.idx;
    for (let guard = 0; j !== undefined && guard < 40; guard++) {
      const id = 'code:' + items[j].id;
      if (N.has(id)) return id;
      j = itemIndex.get(items[j].p);
    }
    return it.o || null;
  });
  const packageNode = new Map();
  for (const n of N.values()) for (const p of n.packages || []) packageNode.set(p, n.id);
  extNode = D.externals.map(name => {
    if (N.has('x:' + name.slice(4))) return 'x:' + name.slice(4);
    return packageNode.get(name.slice(4).split('::')[0]) || null;
  });
  itemBoundary = items.map(it => (it.o ? boundaryOf(it.o) : null));
  for (const it of items) {
    const p = itemIndex.get(it.p);
    if (p !== undefined && MEMBER_KINDS.has(it.k)) {
      if (!membersOf.has(p)) membersOf.set(p, []);
      membersOf.get(p).push(it.idx);
    }
  }
  D.refs.forEach((r, n) => {
    push(refsOut, r[0], n);
    if (r[1] >= 0) push(refsIn, r[1], n);
  });
  for (const f of D.interfaces) {
    ifaces.set(f.id, f);
    for (const row of f.spec) for (const e of row.entries) for (const m of e.members) if (m.code) memberStatus.set(m.code, m.status);
  }
  for (const c of D.changes) changed.set(c.id, c);
  D.findings.forEach((f, n) => {
    f.n = n;
    const targets = new Set();
    for (const s of f.subjects) {
      const id = subjectNode(s);
      if (id) targets.add(id);
    }
    for (const id of targets) push(findingsOf, id, f);
  });
}
const MEMBER_KINDS = new Set(['field', 'variant', 'method', 'assoc_type', 'assoc_const']);
function push(map, k, v) { let a = map.get(k); if (!a) map.set(k, a = []); a.push(v); }
function orderKey(n) { return n.item ?? 0; }
function boundaryOf(id) {
  for (let n = N.get(id); n; n = n.parent && N.get(n.parent)) if (n.boundary) return n.id;
  return null;
}
function within(id, ancestor) {
  for (let n = N.get(id); n; n = n.parent && N.get(n.parent)) if (n.id === ancestor) return true;
  return false;
}
function ancestors(id) {
  const out = [];
  for (let n = N.get(id); n && n.parent; n = N.get(n.parent)) out.push(n.parent);
  return out;
}
function subjectNode(s) {
  if (s.startsWith('code:')) { const i = itemIndex.get(s.slice(5)); return i === undefined ? null : itemNode[i]; }
  if (s.startsWith('if:')) { const f = D.interfaces.find(x => x.id === s.slice(3)); return f ? f.owner : null; }
  if (s.startsWith('sec:')) return null;
  return N.has(s) ? s : null;
}
function ifaceOfItem(i) {
  for (let j = i, guard = 0; j !== undefined && guard < 40; guard++) {
    if (items[j].i) return items[j].i;
    j = itemIndex.get(items[j].p);
  }
  return null;
}
function itemLabel(i) {
  const it = items[i];
  const parent = items[itemIndex.get(it.p)];
  if (MEMBER_KINDS.has(it.k) && parent) return `${parent.n}::${it.n}`;
  return it.n;
}
function itemPath(it) { return (it.paths && it.paths[0]) || it.id; }

// ---------------------------------------------------------------------------------------------
// View state

const opt = Object.assign({
  view: 'runtime', impl: false, internal: true,
  private: true, tests: false, external: false, tools: false,
  members: 'public', auto: true, right: false, interfaceOnly: false,
}, store.get('options', {}));
let expanded = new Set();
// Boxes the viewer hid: gone with everything in them and every arrow to or from them.
let hiddenBoxes = new Set();
let selection = null; // {type: 'node'|'port'|'edge'|'finding'|'section', id}
const cam = { x: 0, y: 0, k: 1 };
let current = null; // the drawn layout
let shownCache = new Map();

function saveState() {
  store.set('options', opt);
  store.set('expanded', [...expanded]);
  store.set('hidden', [...hiddenBoxes]);
}
// The role a node has from the model, its own or its nearest ancestor's.
function roleOf(id) {
  for (let n = N.get(id); n; n = n.parent ? N.get(n.parent) : null) if (n.role) return n.role;
  return null;
}
const hiddenCache = new Map();
// Hidden by the viewer, or a tool while the view leaves tools out.
function isHidden(id) {
  if (id == null) return false;
  if (hiddenCache.has(id)) return hiddenCache.get(id);
  let out = !opt.tools && roleOf(id) === 'tool';
  if (!out && hiddenBoxes.size) for (let n = N.get(id); n; n = n.parent ? N.get(n.parent) : null) if (hiddenBoxes.has(n.id)) { out = true; break; }
  hiddenCache.set(id, out);
  return out;
}
function setHidden(ids, hide) {
  for (const id of ids) hide ? hiddenBoxes.add(id) : hiddenBoxes.delete(id);
  hiddenCache.clear();
  if (hide && selection && ids.some(id => selection.id === id || within(selection.id, id))) selection = null;
  renderHiddenMarks();
  renderPanel();
  relayout();
}
function renderHiddenMarks() {
  const button = $('#show-hidden');
  button.hidden = !hiddenBoxes.size;
  button.textContent = `${hiddenBoxes.size} hidden · show all`;
  for (const row of $$('[data-outline]')) {
    const off = isHidden(row.dataset.outline);
    row.classList.toggle('off', off);
    const eye = row.querySelector('.eye');
    if (eye) {
      eye.textContent = hiddenBoxes.has(row.dataset.outline) ? 'show' : 'hide';
      eye.hidden = off && !hiddenBoxes.has(row.dataset.outline);
    }
  }
}

function isShown(n) {
  if (shownCache.has(n.id)) return shownCache.get(n.id);
  let shown;
  if (hiddenBoxes.has(n.id) || (!opt.tools && n.role === 'tool')) shown = false;
  else if (n.model) {
    shown = !(n.kind === 'library' && !opt.external) && !(n.auto && !opt.external);
    // A group with no code of its own goes when everything in it does.
    if (shown && n.children.length && !(n.code || []).length) shown = n.children.some(isShown);
  }
  else if (n.id.startsWith('x:')) shown = opt.external;
  else {
    const it = items[n.item];
    if (it.t && !opt.tests) shown = false;
    else if (n.kind === 'module' || n.kind === 'target') shown = n.children.some(isShown);
    else if (opt.interfaceOnly) shown = !!it.i;
    else if (!opt.private && !it.api) shown = false;
    else shown = true;
  }
  shownCache.set(n.id, shown);
  return shown;
}
const shownChildren = n => n.children.filter(isShown);
const expandable = n => shownChildren(n).length > 0;

let visible = new Map();
function computeVisible() {
  visible = new Map();
  const walk = n => {
    visible.set(n.id, n);
    if (expanded.has(n.id)) for (const c of shownChildren(n)) walk(c);
  };
  roots.filter(isShown).forEach(walk);
}
const liftCache = new Map();
function visibleAncestor(id) {
  if (id == null) return null;
  if (liftCache.has(id)) return liftCache.get(id);
  let n = N.get(id);
  while (n && !visible.has(n.id)) n = n.parent ? N.get(n.parent) : null;
  const out = n ? n.id : null;
  liftCache.set(id, out);
  return out;
}

function forbidden(sourceBoundary, targetNode) {
  for (const id of [sourceBoundary, ...ancestors(sourceBoundary)]) {
    const rules = N.get(id)?.rules?.must_not_depend || [];
    for (const other of rules) if (within(targetNode, other) && !within(sourceBoundary, other)) return true;
  }
  return false;
}

// Edges between what is visible: every reference lifted to the nearest visible box, through the
// port of the interface it uses when it crosses from one part to another.
function computeEdges() {
  liftCache.clear();
  const agg = new Map();
  const add = (s, t, cls, count, ref, label) => {
    const merged = USE_RANK[cls.split(' ')[0]] !== undefined;
    const key = merged ? `${s}|${t}|use` : `${s}|${t}|${cls}`;
    let e = agg.get(key);
    if (!e) agg.set(key, e = { s, t, cls, count: 0, refs: [], labels: new Set(), kinds: {} });
    if (merged) {
      const [base, impl] = cls.split(' ');
      e.kinds[base] = (e.kinds[base] || 0) + count;
      const worst = Object.keys(e.kinds).sort((a, b) => USE_RANK[a] - USE_RANK[b])[0];
      e.allImpl = (e.allImpl ?? true) && !!impl;
      e.cls = worst + (e.allImpl ? ' impl' : '');
    }
    e.count += count;
    if (ref != null && e.refs.length < 400) e.refs.push(ref);
    if (label) e.labels.add(label);
  };
  const related = (a, b) => a === b || within(a, b) || within(b, a);
  const runtime = opt.view === 'runtime';
  {
    const refs = D.refs;
    for (let r = 0; r < refs.length; r++) {
      const [si, ti, kind, count] = refs[r];
      if (kind === 2 && !opt.impl) continue;
      if (items[si].t && !opt.tests) continue;
      if (ti >= 0 && items[ti].t && !opt.tests) continue;
      const targetNode = ti >= 0 ? itemNode[ti] : extNode[-1 - ti];
      if (isHidden(itemNode[si]) || isHidden(targetNode)) continue;
      const s = visibleAncestor(itemNode[si]);
      let t = visibleAncestor(targetNode);
      if (!s || !t || related(s, t)) continue;
      const sb = itemBoundary[si];
      const tb = ti >= 0 ? itemBoundary[ti] : null;
      let cls;
      if (ti >= 0 && sb && tb && sb !== tb && !within(sb, tb) && !within(tb, sb)) {
        const face = ifaceOfItem(ti);
        if (forbidden(sb, targetNode)) cls = 'forbidden';
        else if (face && ifaces.get(face).shared) continue; // listed in the panel, not drawn
        else cls = face ? 'iface' : 'undeclared';
        if (face) {
          const f = ifaces.get(face);
          if (visible.has(f.owner) && portsShown(f.owner) && !within(s, f.owner)) {
            const port = 'port:' + face;
            if (t !== f.owner && within(t, f.owner)) add(port, t, 'exposes', count, r);
            t = port;
          }
        }
      } else {
        if (!opt.internal) continue;
        cls = 'internal';
      }
      if (kind === 2) cls += ' impl';
      add(s, t, cls, count, r);
    }
  }
  if (runtime) {
    for (const f of D.flows) {
      if (isHidden(f.from) || isHidden(f.to)) continue;
      const s = visibleAncestor(f.from), t = visibleAncestor(f.to);
      if (s && t && !related(s, t)) add(s, t, 'flow', 1, null, f.label);
    }
  }
  for (const f of D.interfaces) {
    if (!visible.has(f.owner)) continue;
    for (const c of f.consumers) {
      if (isHidden(c)) continue;
      const s = visibleAncestor(c);
      if (!s || related(s, f.owner)) continue;
      const used = f.uses.some(u => within(u.consumer, c) || within(c, u.consumer));
      if (!used) add(s, portsShown(f.owner) ? 'port:' + f.id : f.owner, 'planned', 1, null);
    }
  }
  // Each view draws the relation it lays out by: in the runtime view a use shows only inside a box
  // that no flow orders, such as a crate.
  const byFlows = runtime ? new Set(flowOrder().keys()) : new Set();
  const drawn = [...agg.values()].filter(e => {
    if (!runtime || e.cls === 'flow' || e.cls === 'planned') return true;
    const l = lift(e.s, e.t);
    return !l || !byFlows.has(l.lca);
  });
  return drawn.map((e, n) => ({ ...e, id: 'e' + n, label: [...e.labels].join('; ') }));
}

const USE_WORDS = { iface: 'through an interface', undeclared: 'outside every interface', forbidden: 'forbidden by the rules', internal: 'within a part', flow: 'runtime flow', planned: 'planned use', exposes: 'the interface exposes' };
// Uses merged into one arrow take the class of the worst of them.
const USE_RANK = { forbidden: 0, undeclared: 1, iface: 2, internal: 3 };

function interfacesOf(id) { return D.interfaces.filter(f => f.owner === id); }
function interfacesWithin(id) { return D.interfaces.filter(f => within(f.owner, id)); }
// A closed box takes every use on itself; its interfaces show as ports once it is open, or in the
// interfaces view.
function portsShown(id) { return expanded.has(id) || opt.interfaceOnly; }
function portsOf(n) {
  if (!n.model || !portsShown(n.id)) return [];
  return interfacesOf(n.id);
}

// ---------------------------------------------------------------------------------------------
// Sizes

const HEADER = 34;
function memberRows(n) {
  if (opt.members === 'none') return [];
  const members = membersOf.get(n.item) || [];
  const rows = [];
  for (const m of members) {
    const it = items[m];
    if (it.t) continue;
    if (opt.members === 'public' && !it.api) continue;
    if (it.k === 'method' && it.tr && opt.members !== 'all') continue;
    rows.push({ i: m, text: memberText(it), priv: !it.api });
  }
  const max = 18;
  if (rows.length > max) {
    const more = rows.length - max + 1;
    rows.length = max - 1;
    rows.push({ i: null, text: `… ${more} more`, priv: true });
  }
  return rows;
}
function memberText(it) {
  let s = (it.s || it.n).replace(/^\s*(pub(\([^)]*\))?\s+)?/, '');
  s = s.replace(/^(async\s+|const\s+|unsafe\s+)*fn\s+/, '').replace(/^type\s+/, 'type ').replace(/\s+where\s.*$/, '');
  if (it.tr) s = `${it.tr.split('::').pop()}: ${s}`;
  return clip(s.replace(/\s+/g, ' '), 64);
}
function subtitle(n) {
  if (n.model) {
    const crates = (n.code || []).map(c => c.replace('/', '::')).join(', ');
    return [n.kind, crates].filter(Boolean).join(' · ');
  }
  if (n.id.startsWith('x:')) return 'external';
  return '';
}
function leafSize(n) {
  if (n.model) {
    // Room on the right for the finding badge and the open toggle.
    const w = Math.max(measure(n.name, 14, 800) + 84, measure(summary(n), 11) + 30);
    return [Math.max(150, w), 60];
  }
  if (n.id.startsWith('x:')) return [measure(n.name, 11, 400, true) + 22, 26];
  const it = items[n.item];
  if (n.kind === 'module' || n.kind === 'target') return [Math.max(120, measure(n.name, 13, 800) + 64), 40];
  if (TYPE_KINDS.has(n.kind)) {
    const rows = memberRows(n);
    const head = measure(n.name, 13, 800) + measure(KIND_WORD[n.kind], 10, 400, true) + 40;
    const w = Math.max(head, ...rows.map(r => measure(r.text, 10.5, 400, true) + 20), 90);
    return [Math.min(w, 520), 30 + rows.length * 14 + (rows.length ? 6 : 0)];
  }
  const text = shortSignature(it);
  return [Math.min(measure(text, 10.5, 400, true) + 24, 520), 28];
}
function shortSignature(it) {
  if (it.k === 'impl') return clip(it.n, 70);
  let s = (it.s || it.n).replace(/^\s*(pub(\([^)]*\))?\s+)?/, '').replace(/\s+where\s.*$/, '').replace(/\s+/g, ' ');
  return clip(s, 70);
}

// ---------------------------------------------------------------------------------------------
// Layout

let elk;
function makeElk() {
  const inline = document.getElementById('elk-worker-source');
  if (inline) {
    const url = URL.createObjectURL(new Blob([inline.textContent], { type: 'text/javascript' }));
    return new ELK({ workerFactory: () => new Worker(url) });
  }
  return new ELK({ workerUrl: 'vendor/elk-worker.min.js' });
}

// Each open box is laid out on its own (SEPARATE_CHILDREN), which keeps boxes as small as their
// contents. ELK sees every arrow lifted to the two siblings it runs between, in the box that holds
// both; that decides the order of the boxes. An arrow between true siblings keeps ELK's route; one
// that crosses box borders is drawn as a curve between its ends.
function visibleParent(id) {
  if (id.startsWith('port:')) return ifaces.get(id.slice(5)).owner;
  const n = N.get(id);
  return n && n.parent && visible.has(n.parent) ? n.parent : 'root';
}
function chain(id) {
  const out = [id];
  while (out[out.length - 1] !== 'root') out.push(visibleParent(out[out.length - 1]));
  return out;
}
// The two siblings an arrow runs between, in the box that holds both.
function lift(a, b) {
  const ca = chain(a), cb = chain(b);
  const inA = new Set(ca);
  const lca = cb.find(id => inA.has(id));
  if (!lca || lca === a || lca === b) return null;
  const s = ca[ca.indexOf(lca) - 1], t = cb[cb.indexOf(lca) - 1];
  return s && t && s !== t ? { lca, s, t } : null;
}
// The flows between the boxes of each open box, each pointing away from where data enters it: a
// walk along the flows from the boxes that flows from outside reach (else from those no flow
// reaches) keeps every flow it follows and drops each flow back to a box still on its path.
function flowOrder() {
  const pairs = new Map(), entries = new Map();
  for (const f of D.flows) {
    if (isHidden(f.from) || isHidden(f.to)) continue;
    const a = visibleAncestor(f.from), b = visibleAncestor(f.to);
    if (!a || !b) continue;
    const l = lift(a, b);
    if (l) push(pairs, l.lca, [l.s, l.t]);
    const ca = new Set(chain(a)), cb = chain(b);
    for (let k = 1; k < cb.length && !ca.has(cb[k]); k++) push(entries, cb[k], cb[k - 1]);
  }
  const out = new Map();
  for (const [lca, list] of pairs) {
    const next = new Map();
    for (const [a, b] of list) if (a !== b) push(next, a, b);
    const reached = new Set(list.map(([, b]) => b));
    const starts = [...(entries.get(lca) || []), ...list.map(([a]) => a).filter(a => !reached.has(a)), ...list.flat()];
    const state = new Map(), kept = [];
    const walk = n => {
      state.set(n, 'open');
      for (const m of next.get(n) || []) {
        if (state.get(m) === 'open' || kept.some(([c, d]) => c === m && d === n)) continue;
        kept.push([n, m]);
        if (!state.has(m)) walk(m);
      }
      state.set(n, 'done');
    };
    for (const n of starts) if (!state.has(n)) walk(n);
    out.set(lca, kept.filter(([a, b], k) => kept.findIndex(([c, d]) => c === a && d === b) === k));
  }
  return out;
}

// What ELK lays out by. Where the model's runtime flows run between the boxes of a box, they alone
// decide its order, so the parts stand in the order data passes through them (clients, front end,
// port, realtime, bus, ring). Code uses decide the order only where no flow does, such as inside a
// crate, and are drawn either way.
function proxies(edges) {
  const byContainer = new Map(), proxyOf = new Map(), keys = new Map(), byFlows = new Set();
  const proxy = (lca, s, t, kind) => {
    const key = `${s}|${t}|${kind}`;
    let id = keys.get(key);
    if (!id) {
      id = 'p' + keys.size;
      keys.set(key, id);
      push(byContainer, lca, { id, sources: [s], targets: [t] });
    }
    return id;
  };
  for (const [lca, pairs] of opt.view === 'runtime' ? flowOrder() : []) {
    byFlows.add(lca);
    for (const [a, b] of pairs) proxy(lca, a, b, 'flow');
  }
  for (const e of edges) {
    if (e.cls.startsWith('exposes')) continue;
    const l = lift(e.s, e.t);
    if (!l) continue;
    const direct = l.s === e.s && l.t === e.t;
    if (e.cls.startsWith('flow')) {
      // Along its layout edge, or along the one the other way, reversed.
      const there = keys.get(`${l.s}|${l.t}|flow`), back = keys.get(`${l.t}|${l.s}|flow`);
      if (direct && there) proxyOf.set(e.id, { id: there });
      else if (direct && back) proxyOf.set(e.id, { id: back, reverse: true });
      continue;
    }
    if (byFlows.has(l.lca)) continue;
    const id = proxy(l.lca, l.s, l.t, 'use');
    if (direct) proxyOf.set(e.id, { id });
  }
  return { byContainer, proxyOf };
}

function buildGraph(edges) {
  const common = {
    'elk.algorithm': 'layered',
    'elk.direction': opt.right ? 'RIGHT' : 'DOWN',
    'elk.edgeRouting': 'ORTHOGONAL',
    'elk.layered.spacing.nodeNodeBetweenLayers': '36',
    'elk.spacing.nodeNode': '22',
    'elk.spacing.edgeNode': '12',
    'elk.spacing.edgeEdge': '6',
    'elk.spacing.componentComponent': '30',
    'elk.layered.considerModelOrder.strategy': 'NODES_AND_EDGES',
    'elk.layered.nodePlacement.strategy': 'NETWORK_SIMPLEX',
    'elk.separateConnectedComponents': 'true',
    'elk.aspectRatio': '1.6',
  };
  const { byContainer, proxyOf } = proxies(edges);
  const make = n => {
    const kids = expanded.has(n.id) ? shownChildren(n) : [];
    const node = { id: n.id, layoutOptions: {} };
    if (kids.length) {
      node.children = kids.map(make);
      node.edges = byContainer.get(n.id) || [];
      Object.assign(node.layoutOptions, common);
      // Many unconnected boxes, such as the items of a module, pack into rows.
      if (!node.edges.length && kids.length > 3) {
        node.layoutOptions['elk.algorithm'] = 'rectpacking';
        node.layoutOptions['elk.aspectRatio'] = '1.8';
      }
      node.layoutOptions['elk.padding'] = `[top=${HEADER + 6},left=14,bottom=14,right=14]`;
      node.layoutOptions['elk.nodeSize.minimum'] = `(${Math.max(160, measure(n.name, 14, 800) + 70)}, 60)`;
      node.layoutOptions['elk.nodeSize.constraints'] = 'MINIMUM_SIZE';
    } else {
      [node.width, node.height] = leafSize(n);
    }
    const ports = portsOf(n);
    if (ports.length) {
      node.ports = ports.map(f => ({
        id: 'port:' + f.id, width: 14, height: 14,
        layoutOptions: { 'elk.port.borderOffset': '-7' },
        labels: [{ text: f.name, width: measure(f.name, 11, 600) + 6, height: 14 }],
      }));
      node.layoutOptions['elk.portConstraints'] = 'FREE';
      node.layoutOptions['elk.portLabels.placement'] = 'OUTSIDE';
      // Port labels sit beside their ports: ports keep a label's width apart.
      // A box grows to keep its ports apart.
      if (node.width) {
        node.layoutOptions['elk.nodeSize.minimum'] = `(${node.width}, ${node.height})`;
      }
      node.layoutOptions['elk.nodeSize.constraints'] = 'MINIMUM_SIZE PORTS PORT_LABELS';
      node.layoutOptions['elk.spacing.portPort'] = String(Math.max(26, ...ports.map(f => measure(f.name, 11, 600) + 16)));
    }
    return node;
  };
  const graph = {
    id: 'root',
    layoutOptions: {
      ...common,
      'elk.hierarchyHandling': 'SEPARATE_CHILDREN',
      'org.eclipse.elk.json.shapeCoords': 'ROOT',
      'org.eclipse.elk.json.edgeCoords': 'ROOT',
    },
    children: roots.filter(isShown).map(make),
    edges: byContainer.get('root') || [],
  };
  return { graph, proxyOf };
}

function extract(result, edges, proxyOf) {
  const pos = new Map(), ports = new Map(), containers = new Set();
  const walk = n => {
    if (n.id !== 'root') pos.set(n.id, { x: n.x, y: n.y, w: n.width, h: n.height });
    if (n.children && n.children.length && n.id !== 'root') containers.add(n.id);
    for (const p of n.ports || []) {
      const label = p.labels && p.labels[0];
      ports.set(p.id, { x: p.x, y: p.y, w: p.width, h: p.height, owner: n.id, lx: label ? label.x : 0, ly: label ? label.y : 0 });
    }
    // Shapes, ports, labels and edges all come in root coordinates.
    (n.children || []).forEach(walk);
  };
  walk(result);
  const routes = new Map();
  const collect = n => {
    for (const e of n.edges || []) {
      if (!e.sections) continue;
      const pts = [];
      for (const s of e.sections) pts.push(s.startPoint, ...(s.bendPoints || []), s.endPoint);
      routes.set(e.id, pts);
    }
    (n.children || []).forEach(collect);
  };
  collect(result);
  const out = [];
  for (const e of edges) {
    const via = proxyOf.get(e.id);
    let pts = via && routes.get(via.id);
    // A flow back over a pair runs beside the one there, a few pixels off.
    if (pts && via.reverse) pts = pts.map(p => ({ x: p.x + 5, y: p.y + 5 })).reverse();
    if (pts) {
      const mid = polylineMiddle(pts);
      out.push({ ...e, d: pathFor(pts), lx: mid.x, ly: mid.y });
      continue;
    }
    const a = pos.get(e.s) || ports.get(e.s), b = ports.get(e.t) || pos.get(e.t);
    if (!a || !b) continue;
    out.push({ ...e, ...curve(a, b, e, ports.has(e.t), ports.has(e.s)) });
  }
  return { pos, ports, containers, edges: out };
}

function polylineMiddle(pts) {
  let total = 0;
  for (let k = 1; k < pts.length; k++) total += Math.hypot(pts[k].x - pts[k - 1].x, pts[k].y - pts[k - 1].y);
  let left = total / 2;
  for (let k = 1; k < pts.length; k++) {
    const d = Math.hypot(pts[k].x - pts[k - 1].x, pts[k].y - pts[k - 1].y);
    if (d >= left && d > 0) return { x: pts[k - 1].x + (pts[k].x - pts[k - 1].x) * left / d, y: pts[k - 1].y + (pts[k].y - pts[k - 1].y) * left / d };
    left -= d;
  }
  return pts[0];
}
function spread(key, width) {
  let h = 0;
  for (let k = 0; k < key.length; k++) h = (h * 31 + key.charCodeAt(k)) | 0;
  return ((Math.abs(h) % 9) - 4) / 9 * Math.min(width * 0.7, 120);
}
// A curve from box a to box b, leaving and entering on the sides that face each other.
function curve(a, b, e, toPort, fromPort) {
  const ac = { x: a.x + a.w / 2, y: a.y + a.h / 2 }, bc = { x: b.x + b.w / 2, y: b.y + b.h / 2 };
  let p0, p1, c0, c1;
  const below = b.y > a.y + a.h + 4, above = b.y + b.h < a.y - 4;
  if (below || above) {
    const sy = below ? a.y + a.h : a.y, ty = below ? b.y : b.y + b.h;
    p0 = fromPort ? ac : { x: ac.x + spread(e.t, a.w), y: sy };
    p1 = toPort ? bc : { x: bc.x + spread(e.s, b.w), y: ty };
    const bend = Math.max(30, Math.abs(p1.y - p0.y) / 2) * (below ? 1 : -1);
    c0 = { x: p0.x, y: p0.y + bend }; c1 = { x: p1.x, y: p1.y - bend };
  } else {
    const right = bc.x > ac.x;
    p0 = fromPort ? ac : { x: right ? a.x + a.w : a.x, y: ac.y + spread(e.t, a.h) / 2 };
    p1 = toPort ? bc : { x: right ? b.x : b.x + b.w, y: bc.y + spread(e.s, b.h) / 2 };
    const bend = Math.max(30, Math.abs(p1.x - p0.x) / 2) * (right ? 1 : -1);
    c0 = { x: p0.x + bend, y: p0.y }; c1 = { x: p1.x - bend, y: p1.y };
  }
  const m = { x: (p0.x + 3 * c0.x + 3 * c1.x + p1.x) / 8, y: (p0.y + 3 * c0.y + 3 * c1.y + p1.y) / 8 };
  return { d: `M${p0.x},${p0.y}C${c0.x},${c0.y} ${c1.x},${c1.y} ${p1.x},${p1.y}`, lx: m.x, ly: m.y, crossing: true };
}

let layoutToken = 0;
async function relayout(anchor) {
  shownCache = new Map();
  computeVisible();
  const edges = computeEdges();
  const { graph, proxyOf } = buildGraph(edges);
  const token = ++layoutToken;
  const busy = setTimeout(() => { $('#busy').hidden = false; }, 150);
  let result;
  try {
    result = await elk.layout(graph);
  } catch (error) {
    clearTimeout(busy);
    $('#busy').hidden = true;
    console.error(error);
    $('#busy').textContent = 'Layout failed: ' + error.message;
    $('#busy').hidden = false;
    return;
  }
  clearTimeout(busy);
  if (token !== layoutToken) return;
  $('#busy').hidden = true;
  const next = extract(result, edges, proxyOf);
  const previous = current;
  if (anchor && previous && previous.pos.has(anchor.id) && next.pos.has(anchor.id)) {
    const b = next.pos.get(anchor.id);
    // Keep the anchor's point where it was on the screen.
    cam.x = anchor.sx - (b.x + b.w * anchor.fx) * cam.k;
    cam.y = anchor.sy - (b.y + b.h * anchor.fy) * cam.k;
  }
  current = next;
  draw(previous);
  saveState();
  renderOutlineMarks();
}

// ---------------------------------------------------------------------------------------------
// Drawing

const layers = {};
function draw(previous) {
  for (const k of ['containers', 'edges', 'leaves', 'ports', 'labels']) {
    layers[k] = $('#layer-' + k);
    layers[k].replaceChildren();
  }
  const order = [...current.pos.keys()].sort((a, b) => N.get(a).depth - N.get(b).depth);
  const groups = [];
  for (const id of order) {
    const n = N.get(id), r = current.pos.get(id);
    const g = drawNode(n, r, current.containers.has(id));
    groups.push([g, id, r]);
  }
  for (const [id, p] of current.ports) drawPort(id, p);
  // Edge labels keep off closed boxes and off each other.
  placed = [...current.pos].filter(([id]) => !current.containers.has(id)).map(([, r]) => r);
  for (const e of current.edges) drawEdge(e);
  applyCamera();
  applySelection();
  // Tweening hundreds of boxes costs more than it shows.
  if (previous && !reduceMotion && groups.length < 400) animateFrom(previous, groups);
}

function nodeClasses(n, container) {
  const c = ['node', container ? 'container' : 'leaf', 'depth-' + Math.min(n.depth, 3)];
  if (n.model) c.push('model', n.status || 'built', 'k-' + n.kind);
  else if (n.id.startsWith('x:')) c.push('external');
  else {
    const it = items[n.item];
    c.push('code', 'k-' + n.kind);
    if (it.api) c.push('api');
    if (it.t) c.push('test');
  }
  return c.join(' ');
}

function drawNode(n, r, container) {
  const layer = container ? layers.containers : layers.leaves;
  const g = el('g', { class: nodeClasses(n, container), 'data-id': n.id, transform: `translate(${r.x},${r.y})` }, layer);
  el('rect', { class: 'box', width: r.w, height: r.h, rx: n.model ? 10 : 5 }, g);
  const canOpen = expandable(n);
  if (container) {
    const title = el('text', { class: 'title ctitle', x: 12, y: 21 }, g);
    title.textContent = n.name;
    const sub = subtitle(n);
    const room = r.w - measure(n.name, 14, 800) - 90;
    if (sub && room > 40) {
      const s = el('text', { class: 'sub', x: 12 + measure(n.name, 14, 800) + 10, y: 21 }, g);
      let text = sub;
      while (text.length > 4 && measure(text, 11) > room) text = text.slice(0, -2);
      s.textContent = text === sub ? sub : text.trimEnd() + '…';
    }
  } else if (n.model || n.id.startsWith('x:')) {
    const title = el('text', { class: 'title', x: 12, y: n.model ? 24 : 17 }, g);
    if (!n.model) { title.setAttribute('class', 'member'); }
    title.textContent = n.name;
    if (n.model) {
      const s = el('text', { class: 'sub', x: 12, y: 44 }, g);
      s.textContent = summary(n);
    }
  } else if (n.kind === 'module' || n.kind === 'target') {
    el('text', { class: 'kind', x: 10, y: 15 }, g).textContent = KIND_WORD[n.kind];
    el('text', { class: 'title', x: 10, y: 31 }, g).textContent = n.name;
  } else if (TYPE_KINDS.has(n.kind)) {
    const it = items[n.item];
    el('text', { class: 'kind', x: 8, y: 19 }, g).textContent = KIND_WORD[n.kind];
    el('text', { class: 'title', x: 14 + measure(KIND_WORD[n.kind], 10, 400, true), y: 20 }, g).textContent = it.n;
    const rows = memberRows(n);
    if (rows.length) el('line', { class: 'sep', x1: 0, x2: r.w, y1: 28, y2: 28 }, g);
    rows.forEach((row, k) => {
      const status = row.i != null ? memberStatus.get(items[row.i].id) : null;
      const t = el('text', { class: 'member' + (row.priv ? ' priv' : '') + (status === 'differs' ? ' differs' : ''), x: 10, y: 41 + k * 14 }, g);
      t.textContent = row.text;
    });
  } else {
    const it = items[n.item];
    el('text', { class: 'member', x: 10, y: 18 }, g).textContent = shortSignature(it);
  }
  if (canOpen) {
    const tg = el('g', { class: 'tg', transform: `translate(${r.w - 16},${container ? 17 : 16})` }, g);
    el('circle', { class: 'toggle', r: 9 }, tg);
    el('text', { class: 'toggle-t' }, tg).textContent = container ? '−' : '+';
    tg.addEventListener('click', ev => { ev.stopPropagation(); toggle(n.id, ev); });
  }
  const marks = badgeFor(n, container);
  if (marks) {
    const b = el('g', { class: 'badge ' + marks.severity, transform: `translate(${r.w - (canOpen ? 36 : 14)},${container ? 17 : 14})` }, g);
    el('circle', { r: 8 }, b);
    el('text', {}, b).textContent = marks.count > 99 ? '99' : marks.count;
  }
  if (!n.model && n.item != null && changed.has(items[n.item].id)) {
    el('text', { class: 'delta', x: r.w - 12, y: r.h - 6 }, g).textContent = 'Δ';
  }
  return g;
}

function summary(n) {
  const counts = {};
  const count = m => {
    for (const c of shownChildren(m)) {
      if (c.model) { counts.parts = (counts.parts || 0) + 1; count(c); }
      else if (c.kind === 'module' || c.kind === 'target') count(c);
      else if (TYPE_KINDS.has(c.kind)) counts.types = (counts.types || 0) + 1;
      else counts.functions = (counts.functions || 0) + 1;
    }
  };
  count(n);
  const parts = [];
  if (counts.parts) parts.push(`${counts.parts} part${counts.parts > 1 ? 's' : ''}`);
  if (counts.types) parts.push(`${counts.types} type${counts.types > 1 ? 's' : ''}`);
  if (counts.functions) parts.push(`${counts.functions} other`);
  const faces = interfacesWithin(n.id).length;
  if (faces) parts.push(`${faces} interface${faces > 1 ? 's' : ''}`);
  return parts.join(' · ') || subtitle(n) || n.kind;
}

function badgeFor(n, container) {
  // A closed box counts what is inside it; an open one only what is its own.
  const list = [];
  const collect = m => {
    for (const f of findingsOf.get(m.id) || []) list.push(f);
    if (!container) for (const c of m.children) collect(c);
  };
  collect(n);
  const shown = list.filter(f => f.severity !== 'info' && checkFilter[f.severity]);
  if (!shown.length) return null;
  const unique = new Set(shown);
  const severity = SEV.find(s => shown.some(f => f.severity === s));
  return { count: unique.size, severity };
}

function drawPort(id, p) {
  const face = ifaces.get(id.slice(5));
  const g = el('g', { class: 'port ' + face.status, 'data-port': id }, layers.ports);
  el('circle', { cx: p.x + p.w / 2, cy: p.y + p.h / 2, r: 6.5 }, g);
  const t = el('text', { x: p.lx, y: p.ly + 11 }, g);
  t.textContent = face.name;
  g.addEventListener('click', ev => { ev.stopPropagation(); select({ type: 'port', id: face.id }); });
  g.addEventListener('pointerenter', ev => tip(ev, `<b>${esc(face.name)}</b><br>interface of ${esc(N.get(face.owner).name)} · ${face.items.length} item(s) · ${esc(face.status)}`));
  g.addEventListener('pointerleave', hideTip);
}

function pathFor(pts) {
  if (!pts.length) return '';
  let d = `M${pts[0].x},${pts[0].y}`;
  for (let k = 1; k < pts.length; k++) {
    const p = pts[k], prev = pts[k - 1], next = pts[k + 1];
    if (next) {
      const r = Math.min(6, Math.hypot(p.x - prev.x, p.y - prev.y) / 2, Math.hypot(next.x - p.x, next.y - p.y) / 2);
      const ax = p.x - Math.sign(p.x - prev.x) * r, ay = p.y - Math.sign(p.y - prev.y) * r;
      const bx = p.x + Math.sign(next.x - p.x) * r, by = p.y + Math.sign(next.y - p.y) * r;
      d += `L${ax},${ay}Q${p.x},${p.y} ${bx},${by}`;
    } else d += `L${p.x},${p.y}`;
  }
  return d;
}

let placed = [];
function drawEdge(e) {
  const g = el('g', { class: 'edge ' + e.cls, 'data-edge': e.id }, layers.edges);
  const d = e.d;
  if (e.crossing) g.classList.add('crossing');
  if (roleOf(e.s) === 'wiring') g.classList.add('wiring');
  el('path', { class: 'hitline', d }, g);
  const width = e.cls.startsWith('flow') ? 2.2 : Math.min(5, 1 + Math.log2(1 + e.count) * 0.7);
  el('path', { class: 'line', d, 'stroke-width': width }, g);
  if (e.label && e.lx != null) {
    // A label that would cover one already drawn is left to the tooltip.
    const text = clip(e.label, 60);
    const box = { x: e.lx + 4, y: e.ly - 15, w: measure(text, 11), h: 14 };
    const free = !placed.some(b => box.x < b.x + b.w && b.x < box.x + box.w && box.y < b.y + b.h && b.y < box.y + box.h);
    if (free) {
      placed.push(box);
      const t = el('text', { class: 'edge-label', x: box.x, y: e.ly - 4 }, layers.labels);
      t.textContent = text;
    }
  }
  g.addEventListener('click', ev => { ev.stopPropagation(); select({ type: 'edge', id: e.id }); });
  g.addEventListener('pointerenter', ev => tip(ev, edgeTip(e)));
  g.addEventListener('pointerleave', hideTip);
}
function nodeName(id) {
  if (id.startsWith('port:')) return (ifaces.get(id.slice(5))?.name || id) + ' (interface)';
  return N.get(id)?.name || id;
}
function edgeTip(e) {
  const what = USE_WORDS[e.cls.split(' ')[0]] || e.cls;
  const kinds = Object.entries(e.kinds || {});
  let n;
  if (e.label) n = `${esc(e.label)} · ${esc(what)}`;
  else if (kinds.length > 1) n = kinds.sort((a, b) => USE_RANK[a[0]] - USE_RANK[b[0]]).map(([k, c]) => `${c} ${esc(USE_WORDS[k])}`).join(', ');
  else n = `${e.count} reference${e.count > 1 ? 's' : ''} · ${esc(what)}`;
  return `<b>${esc(nodeName(e.s))}</b> → <b>${esc(nodeName(e.t))}</b><br>${n}`;
}

// Tween from the previous layout: boxes move from where they were; new ones grow out of their
// parent's old place.
function animateFrom(previous, groups) {
  const start = performance.now(), duration = 360;
  const from = groups.map(([g, id, r]) => {
    let a = previous.pos.get(id);
    let fresh = false;
    if (!a) {
      fresh = true;
      let p = N.get(id);
      while (p && !previous.pos.has(p.id)) p = p.parent ? N.get(p.parent) : null;
      const base = p ? previous.pos.get(p.id) : r;
      a = { x: base.x + base.w / 2 - r.w / 2, y: base.y + base.h / 2 - r.h / 2, w: r.w, h: r.h };
    }
    return [g, a, r, fresh, g.querySelector('.box')];
  });
  layers.edges.style.opacity = 0;
  layers.ports.style.opacity = 0;
  layers.labels.style.opacity = 0;
  const ease = t => (t < 0.5 ? 2 * t * t : 1 - (-2 * t + 2) ** 2 / 2);
  const step = now => {
    const t = Math.min(1, (now - start) / duration), e = ease(t);
    for (const [g, a, b, fresh, box] of from) {
      const x = a.x + (b.x - a.x) * e, y = a.y + (b.y - a.y) * e;
      g.setAttribute('transform', `translate(${x},${y})`);
      box.setAttribute('width', a.w + (b.w - a.w) * e);
      box.setAttribute('height', a.h + (b.h - a.h) * e);
      if (fresh) g.style.opacity = e;
    }
    if (t < 1) requestAnimationFrame(step);
    else {
      for (const [g, , b, , box] of from) { box.setAttribute('width', b.w); box.setAttribute('height', b.h); g.style.opacity = ''; }
      for (const k of ['edges', 'ports', 'labels']) layers[k].style.opacity = '';
    }
  };
  requestAnimationFrame(step);
}

// ---------------------------------------------------------------------------------------------
// Camera

const svg = $('#canvas');
const viewport = $('#viewport');
function applyCamera() {
  viewport.setAttribute('transform', `translate(${cam.x},${cam.y}) scale(${cam.k})`);
  const k = cam.k;
  const cls = [];
  if (k < 0.62) cls.push('no-members');
  if (k < 0.45) cls.push('no-subs');
  if (k < 0.2) cls.push('no-titles');
  viewport.setAttribute('class', cls.join(' '));
  // Container titles stay readable as you zoom out, like place names on a map.
  if (!current) return;
  for (const t of $$('.ctitle', layers.containers)) {
    const id = t.parentNode.getAttribute('data-id');
    const r = current.pos.get(id);
    if (!r) continue;
    // Below the scale where subtitles go, the title has the header to itself.
    const wanted = k < 0.45 ? Math.min(14 / k, r.h * 0.18, (r.w - 40) / Math.max(4, t.textContent.length * 0.62)) : 14;
    t.style.fontSize = Math.min(30, Math.max(14, wanted)) + 'px';
  }
}
function size() { const b = svg.getBoundingClientRect(); return [b.width, b.height]; }
function bounds(ids) {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const id of ids) {
    const r = current.pos.get(id) || current.ports.get(id);
    if (!r) continue;
    x0 = Math.min(x0, r.x); y0 = Math.min(y0, r.y); x1 = Math.max(x1, r.x + r.w); y1 = Math.max(y1, r.y + r.h);
  }
  return x0 === Infinity ? null : { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}
function zoomTo(box, { pad = 0.9, max = 2, animate = true } = {}) {
  if (!box) return;
  const [W, H] = size();
  const k = Math.min(max, Math.max(0.02, Math.min(W / box.w, H / box.h) * pad));
  const target = { k, x: W / 2 - (box.x + box.w / 2) * k, y: H / 2 - (box.y + box.h / 2) * k };
  if (!animate || reduceMotion) { Object.assign(cam, target); applyCamera(); return; }
  const from = { ...cam }, start = performance.now(), duration = 320;
  const step = now => {
    const t = Math.min(1, (now - start) / duration), e = 1 - (1 - t) ** 3;
    cam.k = from.k * (target.k / from.k) ** e;
    cam.x = from.x + (target.x - from.x) * e;
    cam.y = from.y + (target.y - from.y) * e;
    applyCamera();
    if (t < 1) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}
function fit() { if (current) zoomTo(bounds(current.pos.keys()), { pad: 0.94, max: 1.4 }); }

let pointer = null, pinch = null, moved = false;
const active = new Map();
svg.addEventListener('pointerdown', ev => {
  active.set(ev.pointerId, { x: ev.clientX, y: ev.clientY });
  if (active.size === 2) {
    const [a, b] = [...active.values()];
    pinch = { d: Math.hypot(a.x - b.x, a.y - b.y), k: cam.k, cx: (a.x + b.x) / 2, cy: (a.y + b.y) / 2, x: cam.x, y: cam.y };
    return;
  }
  pointer = { x: ev.clientX, y: ev.clientY, cx: cam.x, cy: cam.y };
  moved = false;
  svg.setPointerCapture(ev.pointerId);
});
svg.addEventListener('pointermove', ev => {
  if (active.has(ev.pointerId)) active.set(ev.pointerId, { x: ev.clientX, y: ev.clientY });
  if (pinch && active.size === 2) {
    const [a, b] = [...active.values()];
    const d = Math.hypot(a.x - b.x, a.y - b.y);
    const rect = svg.getBoundingClientRect();
    const k = Math.max(0.02, Math.min(6, pinch.k * d / pinch.d));
    const px = pinch.cx - rect.left, py = pinch.cy - rect.top;
    cam.x = px - (px - pinch.x) * (k / pinch.k);
    cam.y = py - (py - pinch.y) * (k / pinch.k);
    cam.k = k;
    applyCamera();
    return;
  }
  if (!pointer) return;
  const dx = ev.clientX - pointer.x, dy = ev.clientY - pointer.y;
  if (!moved && Math.hypot(dx, dy) > 4) { moved = true; svg.classList.add('dragging'); }
  if (moved) { cam.x = pointer.cx + dx; cam.y = pointer.cy + dy; applyCamera(); }
});
const endPointer = ev => {
  active.delete(ev.pointerId);
  if (active.size < 2) pinch = null;
  svg.classList.remove('dragging');
  if (pointer && !moved && ev.type === 'pointerup') {
    const target = ev.target.closest('[data-id]');
    if (target) select({ type: 'node', id: target.getAttribute('data-id') });
    else if (!ev.target.closest('.edge, .port')) select(null);
  }
  pointer = null;
};
svg.addEventListener('pointerup', endPointer);
svg.addEventListener('pointercancel', endPointer);
svg.addEventListener('dblclick', ev => {
  const target = ev.target.closest('[data-id]');
  if (target) toggle(target.getAttribute('data-id'), ev);
});

let wheelTimer = null, wheelDirection = 0, lastWheel = null;
svg.addEventListener('wheel', ev => {
  ev.preventDefault();
  const rect = svg.getBoundingClientRect();
  const px = ev.clientX - rect.left, py = ev.clientY - rect.top;
  const factor = Math.exp(-ev.deltaY * (ev.deltaMode === 1 ? 0.05 : 0.0016));
  const k = Math.max(0.02, Math.min(6, cam.k * factor));
  cam.x = px - (px - cam.x) * (k / cam.k);
  cam.y = py - (py - cam.y) * (k / cam.k);
  cam.k = k;
  applyCamera();
  hideTip();
  wheelDirection += Math.sign(ev.deltaY);
  lastWheel = { px, py };
  clearTimeout(wheelTimer);
  wheelTimer = setTimeout(() => { autoZoom(wheelDirection, lastWheel); wheelDirection = 0; }, 260);
}, { passive: false });

// Semantic zoom: zooming far enough into a closed box opens it; zooming out of an open box
// until it is small closes it. One step per gesture, anchored where the box is on the screen.
let autoBusy = 0;
function autoZoom(direction, at) {
  if (!opt.auto || !current || performance.now() < autoBusy) return;
  const [W, H] = size();
  const toScreen = r => ({ x: r.x * cam.k + cam.x, y: r.y * cam.k + cam.y, w: r.w * cam.k, h: r.h * cam.k });
  if (direction < 0) {
    let best = null;
    for (const [id, r] of current.pos) {
      if (expanded.has(id)) continue;
      const n = N.get(id);
      if (!expandable(n)) continue;
      const s = toScreen(r);
      const under = at.px >= s.x && at.px <= s.x + s.w && at.py >= s.y && at.py <= s.y + s.h;
      if (!under) continue;
      if (s.w > W * 0.34 || s.h > H * 0.34) if (!best || n.depth > best.n.depth) best = { id, n, s };
    }
    if (best) toggle(best.id, { clientX: at.px + svg.getBoundingClientRect().left, clientY: at.py + svg.getBoundingClientRect().top }, true);
  } else if (direction > 0) {
    // Every open box with nothing open inside it that has become small closes; the camera stays
    // on the one nearest the pointer.
    const small = [];
    for (const id of current.containers) {
      const innermost = !shownChildren(N.get(id)).some(c => current.containers.has(c.id));
      const s = toScreen(current.pos.get(id));
      if (innermost && s.w < W * 0.16 && s.h < H * 0.16) small.push({ id, d: Math.hypot(s.x + s.w / 2 - at.px, s.y + s.h / 2 - at.py) });
    }
    if (!small.length) return;
    small.sort((a, b) => a.d - b.d);
    const anchor = anchorFor(small[0].id, null);
    for (const { id } of small) expanded.delete(id);
    autoBusy = performance.now() + 700;
    relayout(anchor);
  }
}

function anchorFor(id, ev) {
  const r = current?.pos.get(id);
  if (!r) return null;
  const rect = svg.getBoundingClientRect();
  if (ev && ev.clientX != null) {
    const sx = ev.clientX - rect.left, sy = ev.clientY - rect.top;
    const wx = (sx - cam.x) / cam.k, wy = (sy - cam.y) / cam.k;
    return { id, sx, sy, fx: Math.min(1, Math.max(0, (wx - r.x) / r.w)), fy: Math.min(1, Math.max(0, (wy - r.y) / r.h)) };
  }
  return { id, sx: (r.x + r.w / 2) * cam.k + cam.x, sy: (r.y + r.h / 2) * cam.k + cam.y, fx: 0.5, fy: 0.5 };
}

function toggle(id, ev, auto = false) {
  const n = N.get(id);
  if (!n) return;
  if (expanded.has(id)) {
    expanded.delete(id);
    if (auto) for (const d of expanded) if (within(d, id)) expanded.delete(d);
  } else if (expandable(n)) expanded.add(id);
  else return;
  autoBusy = performance.now() + 700;
  relayout(anchorFor(id, ev));
}

// ---------------------------------------------------------------------------------------------
// Selection and highlight

function select(s, { reveal = false, zoom = false } = {}) {
  selection = s;
  applySelection();
  renderPanel();
  renderOutlineMarks();
  if (s && s.type === 'node' && N.get(s.id)?.model && /^[A-Za-z0-9-]+$/.test(s.id)) history.replaceState(null, '', '#' + s.id);
  else if (!s) history.replaceState(null, '', location.pathname + location.search);
  if (zoom && s) {
    const id = s.type === 'port' ? 'port:' + s.id : s.id;
    const box = bounds([id]);
    if (box) zoomTo({ x: box.x - 60, y: box.y - 60, w: box.w + 120, h: box.h + 120 }, { max: 1.1 });
  }
}

function applySelection() {
  $$('.sel, .hit, .dim', viewport).forEach(e => e.classList.remove('sel', 'hit', 'dim'));
  if (!selection || !current) return;
  let focus = null;
  if (selection.type === 'node') focus = selection.id;
  if (selection.type === 'port') focus = 'port:' + selection.id;
  if (selection.type === 'edge') {
    const e = current.edges.find(x => x.id === selection.id);
    $(`[data-edge="${selection.id}"]`, viewport)?.classList.add('sel');
    if (e) for (const id of [e.s, e.t]) $(`[data-id="${cssEscape(id)}"]`, viewport)?.classList.add('hit');
    return;
  }
  if (!focus) return;
  const touches = id => id === focus || (!focus.startsWith('port:') && within(id, focus));
  const neighbours = new Set();
  for (const e of current.edges) {
    const g = $(`[data-edge="${e.id}"]`, viewport);
    if (touches(e.s) || touches(e.t)) { neighbours.add(e.s); neighbours.add(e.t); }
    else g?.classList.add('dim');
  }
  if (focus.startsWith('port:')) $(`[data-port="${cssEscape(focus)}"]`, viewport)?.classList.add('sel');
  else $(`[data-id="${cssEscape(focus)}"]`, viewport)?.classList.add('sel');
  for (const id of neighbours) if (id !== focus) $(`[data-id="${cssEscape(id)}"]`, viewport)?.classList.add('hit');
}
const cssEscape = s => (window.CSS && CSS.escape ? CSS.escape(s) : s.replace(/["\\]/g, '\\$&'));

// Asked for by name: whatever hides a box comes back.
function unhideAround(id) {
  const hiding = [id, ...ancestors(id)].filter(a => hiddenBoxes.has(a));
  if (!hiding.length) return;
  for (const a of hiding) hiddenBoxes.delete(a);
  hiddenCache.clear();
  renderHiddenMarks();
}

// Opens every box around a node so that it is drawn, then selects it.
async function reveal(id, { select: sel = true } = {}) {
  let n = N.get(id);
  if (!n) return;
  unhideAround(id);
  if (!n.model && !n.id.startsWith('x:')) {
    const it = items[n.item];
    let changedOptions = false;
    if (it.t && !opt.tests) { opt.tests = true; changedOptions = true; }
    if (!it.api && !opt.private) { opt.private = true; changedOptions = true; }
    if (opt.interfaceOnly && !it.i) { opt.interfaceOnly = false; changedOptions = true; }
    if (changedOptions) syncOptions();
  }
  for (const a of ancestors(id)) expanded.add(a);
  await relayout();
  if (sel) select({ type: 'node', id }, { zoom: true });
}

// ---------------------------------------------------------------------------------------------
// Tooltip

const tipBox = $('#tooltip');
function tip(ev, html) {
  const rect = $('#canvas-wrap').getBoundingClientRect();
  tipBox.innerHTML = html;
  tipBox.hidden = false;
  const x = Math.min(ev.clientX - rect.left + 14, rect.width - tipBox.offsetWidth - 8);
  tipBox.style.left = Math.max(4, x) + 'px';
  tipBox.style.top = ev.clientY - rect.top + 16 + 'px';
}
function hideTip() { tipBox.hidden = true; }
svg.addEventListener('pointerover', ev => {
  const g = ev.target.closest('[data-id]');
  if (!g || pointer) return;
  const n = N.get(g.getAttribute('data-id'));
  if (!n) return;
  let html = `<b>${esc(n.name)}</b>`;
  if (n.model) html += `<br>${esc(n.kind)} · ${esc(n.status)}`;
  else if (n.item != null) {
    const it = items[n.item];
    html += `<br><code>${esc(clip(it.s || it.n, 200))}</code>`;
    if (it.i) html += `<br>in interface <b>${esc(ifaces.get(it.i)?.name)}</b>`;
  }
  tip(ev, html);
});
svg.addEventListener('pointerout', ev => { if (!ev.relatedTarget || !svg.contains(ev.relatedTarget)) hideTip(); });

// ---------------------------------------------------------------------------------------------
// Panel

const panel = $('#panel');
let panelTab = 'overview';

function renderPanel() {
  if (!selection) {
    panel.innerHTML = `<p class="empty">Select a box, an interface (the circles on a box's edge) or an arrow.</p>${overviewHtml()}`;
    return;
  }
  const s = selection;
  if (s.type === 'node') {
    const n = N.get(s.id);
    if (!n) return;
    if (n.model) panel.innerHTML = modelPanel(n);
    else if (n.id.startsWith('x:')) panel.innerHTML = externalPanel(n);
    else panel.innerHTML = itemPanel(n.item);
  } else if (s.type === 'item') panel.innerHTML = itemPanel(s.id);
  else if (s.type === 'port') panel.innerHTML = interfacePanel(ifaces.get(s.id));
  else if (s.type === 'edge') panel.innerHTML = edgePanel(current.edges.find(e => e.id === s.id));
  else if (s.type === 'finding') panel.innerHTML = findingPanel(D.findings[s.id]);
  else if (s.type === 'section') panel.innerHTML = sectionPanel(s.id);
  else if (s.type === 'change') panel.innerHTML = changePanel(s.id);
  panel.scrollTop = 0;
  const hl = panel.querySelector('.src .hl');
  if (hl) hl.scrollIntoView({ block: 'center' });
}

function overviewHtml() {
  const counts = SEV.map(sev => [sev, D.findings.filter(f => f.severity === sev).length]);
  const faces = D.interfaces;
  const designed = faces.filter(f => f.status === 'designed').length;
  return `<h3>This map</h3>
    <dl><dt>Built</dt><dd>${esc(D.meta.built)}</dd>
    <dt>Code</dt><dd><code>${esc(D.meta.workspace)}</code>${D.meta.git?.commit ? ` at ${esc(D.meta.git.commit)}${D.meta.git.dirty ? ' with uncommitted changes' : ''}` : ''}</dd>
    <dt>Design</dt><dd>${Object.values(D.meta.documents).map(d => esc(d.title)).join('<br>')}</dd>
    <dt>Interfaces</dt><dd>${faces.length}, of which ${designed} have a design section</dd>
    <dt>Checks</dt><dd>${counts.map(([s, n]) => `<span class="chip ${s}">${n} ${s === 'info' ? 'notes' : s + 's'}</span>`).join(' ')}</dd>
    <dt>Baseline</dt><dd>${D.meta.baseline ? `accepted ${esc(D.meta.baseline)}, ${D.changes.length} change(s) since` : 'none yet: <code>./build.py --accept</code>'}</dd></dl>`;
}

function crumbs(id) {
  const chain = ancestors(id).reverse();
  return `<div class="crumbs">${chain.map(a => `<a data-go="${esc(a)}">${esc(N.get(a).name)}</a>`).join(' › ')}</div>`;
}
function chips(...list) { return `<div class="meta">${list.filter(Boolean).join('')}</div>`; }
function findingsHtml(list) {
  if (!list.length) return '<p>None.</p>';
  return list.sort((a, b) => SEV.indexOf(a.severity) - SEV.indexOf(b.severity)).map(f =>
    `<div class="finding ${f.severity}" data-finding="${f.n}">${inlineMd(f.message)}<div class="ev">${esc(f.rule)}</div></div>`).join('');
}
function sectionLink(id) {
  const s = D.sections[id];
  if (!s) return '';
  return `<a data-section="${esc(id)}">${s.number ? esc(s.number) + '. ' : ''}${esc(s.title)}${s.todo ? ' (TODO)' : ''}</a>`;
}
function tabs(names) {
  if (!names.includes(panelTab)) panelTab = names[0];
  return `<div class="ptabs">${names.map(t => `<button data-ptab="${t}" class="${t === panelTab ? 'on' : ''}">${t[0].toUpperCase() + t.slice(1)}</button>`).join('')}</div>`;
}

function modelPanel(n) {
  const row = n.row && D.rows[n.row];
  const faces = interfacesWithin(n.id);
  const consumed = D.interfaces.flatMap(f => f.uses.filter(u => u.consumer === n.id).map(u => ({ f, u })));
  const own = [];
  const gather = m => { for (const f of findingsOf.get(m.id) || []) own.push(f); m.children.forEach(gather); };
  gather(n);
  const unique = [...new Set(own)];
  const t = tabs(['overview', 'design', 'findings']);
  let body = '';
  if (panelTab === 'overview') {
    body += row ? `<dl>${row.header.map((h, k) => `<dt>${esc(h)}</dt><dd>${inlineMd(row.cells[k] || '')}</dd>`).join('')}</dl>` : '';
    if (n.note) body += `<p>${inlineMd(n.note)}</p>`;
    if (n.code?.length) body += `<h3>Code</h3><p>${n.code.map(c => `<code>${esc(c)}</code>`).join(', ')}</p>`;
    if (faces.length) {
      body += '<h3>Interfaces it offers</h3><ul class="list">' + faces.map(f =>
        `<li><a data-port="${esc(f.id)}">${esc(f.name)}</a> <span class="chip ${esc(f.status)}">${esc(f.status)}</span><span class="n">${f.designed}/${f.items.length} designed · ${f.uses.length} user(s)</span></li>`).join('') + '</ul>';
    }
    if (consumed.length) {
      body += '<h3>Interfaces it uses</h3><ul class="list">' + consumed.sort((a, b) => b.u.count - a.u.count).map(({ f, u }) =>
        `<li><a data-port="${esc(f.id)}">${esc(f.name)}</a>${f.shared ? ' <span class="chip" title="Shared types: their uses are listed here, not drawn">shared</span>' : ''} <span class="n">${esc(N.get(f.owner)?.name)} · ${u.count}×</span></li>`).join('') + '</ul>';
    }
    const rules = n.rules || {};
    if (rules.must_not_depend?.length || rules.must_not_use_packages?.length) {
      body += '<h3>Rules</h3><ul class="list">' +
        (rules.must_not_depend || []).map(r => `<li>must not depend on <a data-go="${esc(r)}">${esc(N.get(r)?.name || r)}</a></li>`).join('') +
        (rules.must_not_use_packages || []).map(p => `<li>must not use the crate <code>${esc(p)}</code></li>`).join('') + '</ul>';
    }
    const kids = shownChildren(n);
    if (kids.length) body += `<h3>Inside</h3><ul class="list">${kids.slice(0, 60).map(c => `<li><a data-go="${esc(c.id)}">${esc(c.name)}</a><span class="n">${esc(c.model ? c.kind : KIND_WORD[c.kind] || c.kind)}</span></li>`).join('')}</ul>`;
  } else if (panelTab === 'design') {
    body += n.doc ? `<p>${sectionLink(n.doc)}</p><div class="doc">${md(D.sections[n.doc].text)}</div>` : '<p>No design section names this part.</p>';
  } else body += findingsHtml(unique);
  return `${crumbs(n.id)}<h2>${esc(n.name)}</h2>${chips(`<span class="chip ${esc(n.status)}">${esc(n.status)}</span>`, `<span class="chip">${esc(n.kind)}</span>`, unique.length ? `<span class="chip warning">${unique.length} finding(s)</span>` : '')}
    <p class="links">${expandable(n) ? `<a class="go" data-toggle="${esc(n.id)}">${expanded.has(n.id) ? 'Close' : 'Open'} this box</a> · ` : ''}<a class="go" data-zoom="${esc(n.id)}">Zoom to it</a> · <a class="go" data-hide="${esc(n.id)}">Hide it</a></p>${t}${body}`;
}

function externalPanel(n) {
  const name = n.ext;
  const idx = D.externals.indexOf(name);
  const users = D.refs.filter(r => r[1] === -1 - idx);
  return `${crumbs(n.id)}<h2>${esc(name.slice(4))}</h2>${chips('<span class="chip external">third-party</span>')}
    <h3>Used by</h3>${refList(users, 'source')}`;
}

function itemPanel(i) {
  const it = items[i];
  const node = itemNode[i];
  const members = (membersOf.get(i) || []).map(m => items[m]).filter(m => !m.t);
  const face = ifaceOfItem(i);
  const t = tabs(['overview', 'uses', 'used by', 'source', 'findings']);
  const own = [...(findingsOf.get('code:' + it.id) || [])];
  for (const f of D.findings) if (f.subjects.includes('code:' + it.id) && !own.includes(f)) own.push(f);
  let body = '';
  if (panelTab === 'overview') {
    body += `<pre>${highlight(it.s || it.n)}</pre>`;
    if (it.ra && it.ra !== it.s) body += `<details><summary>As rust-analyzer shows it</summary><pre>${highlight(it.ra)}</pre></details>`;
    if (it.d) body += `<div class="doc">${md(it.d)}</div>`;
    body += '<dl>';
    if (it.paths?.length) body += `<dt>Public as</dt><dd>${it.paths.map(p => `<code>${esc(p)}</code>`).join('<br>')}</dd>`;
    else body += `<dt>Visibility</dt><dd>${esc(it.v)}${it.api ? '' : ', not public outside its crate'}</dd>`;
    if (face) body += `<dt>Interface</dt><dd><a data-port="${esc(face)}">${esc(ifaces.get(face).name)}</a></dd>`;
    if (it.o) body += `<dt>Part</dt><dd><a data-go="${esc(it.o)}">${esc(N.get(it.o)?.name)}</a></dd>`;
    if (it.tr) body += `<dt>Implements</dt><dd><code>${esc(traitName(it.tr))}</code></dd>`;
    const impls = D.implementations.filter(([type]) => type === i).map(([, tr]) => typeof tr === 'number' ? items[tr].n : traitName(tr));
    if (impls.length) body += `<dt>Implements</dt><dd>${[...new Set(impls)].map(x => `<code>${esc(x)}</code>`).join(', ')}</dd>`;
    const implementors = D.implementations.filter(([, tr]) => tr === i).map(([type]) => type);
    if (implementors.length) body += `<dt>Implemented by</dt><dd>${implementors.map(x => `<a data-item="${x}">${esc(items[x].n)}</a>`).join(', ')}</dd>`;
    if (it.f) body += `<dt>Source</dt><dd><a href="${esc(fileUrl(it.f, it.l))}"><code>${esc(it.f)}:${it.l}</code></a></dd>`;
    body += '</dl>';
    const c = changed.get(it.id);
    if (c) body += `<h3>Changed since the baseline</h3>${changeHtml(c)}`;
    if (members.length) {
      body += `<h3>Members</h3><table class="spec">${members.map(m => {
        const st = memberStatus.get(m.id);
        const mark = st ? `<span class="${esc(st)}" title="${esc(st)}">${{ same: '✓', differs: '≠', missing: '✗', 'not-in-doc': '·' }[st] || ''}</span>` : '';
        return `<tr><td class="st">${mark}</td><td><a data-item="${m.idx}">${esc(m.n)}</a> <span class="chip">${esc(m.k)}</span>${m.api ? '' : ' <span class="chip">private</span>'}<code>${highlight(m.s || '')}</code>${m.d ? `<div class="doc">${md(m.d.split('\n\n')[0])}</div>` : ''}</td></tr>`;
      }).join('')}</table>`;
    }
  } else if (panelTab === 'uses') {
    const list = gatherRefs(i, refsOut);
    body += refList(list, 'target');
  } else if (panelTab === 'used by') {
    const list = gatherRefs(i, refsIn);
    body += refList(list, 'source');
  } else if (panelTab === 'source') {
    body += sourceHtml(it.f, it.a || it.l, it.b || it.l);
  } else body += findingsHtml(own);
  const kind = KIND_WORD[it.k] || it.k;
  const label = MEMBER_KINDS.has(it.k) ? itemLabel(i) : it.n;
  return `${node ? crumbs(node) : ''}<h2>${esc(label)}</h2>${chips(`<span class="chip">${esc(kind)}</span>`, it.api ? '<span class="chip designed">public</span>' : `<span class="chip">${esc(it.v)}</span>`, face ? `<span class="chip">${esc(ifaces.get(face).name)}</span>` : '', it.t ? '<span class="chip">test</span>' : '')}
    <p class="links">${node && N.get(node)?.item !== i ? `<a class="go" data-go="${esc(node)}">Show its box</a> · ` : ''}${node ? `<a class="go" data-zoom="${esc(node)}">Zoom to it</a> · <a class="go" data-hide="${esc(node)}">Hide its box</a>` : ''}</p>${t}${body}`;
}
function traitName(tr) { return String(tr).replace(/^ext:/, '').split('::').slice(-1)[0]; }
function gatherRefs(i, map) {
  const out = [...(map.get(i) || [])];
  for (const m of membersOf.get(i) || []) out.push(...(map.get(m) || []));
  return out;
}
function refList(list, side) {
  if (!list.length) return '<p>None.</p>';
  const groups = new Map();
  for (const r of list) {
    const ref = D.refs[r];
    const other = side === 'target' ? ref[1] : ref[0];
    const key = other >= 0 ? (itemNode[other] || 'code:?') : 'x:' + D.externals[-1 - other];
    push(groups, key, r);
  }
  const rows = [...groups.entries()].map(([key, refs]) => {
    const name = N.get(key)?.name || key.replace(/^x:ext:/, '');
    const total = refs.reduce((n, r) => n + D.refs[r][3], 0);
    const detail = refs.slice(0, 40).map(r => {
      const [s, t, k, n, line] = D.refs[r];
      const other = side === 'target' ? t : s;
      const label = other >= 0 ? itemLabel(other) : D.externals[-1 - other].slice(4);
      const src = items[s];
      return `<li><a data-item="${other >= 0 ? other : ''}">${esc(label)}</a> <span class="chip">${esc(D.meta.refKinds[k])}</span><span class="n"><a data-src="${s}" data-line="${line}">${esc(src.f.split('/').pop())}:${line}</a> ×${n}</span></li>`;
    }).join('');
    return { total, html: `<details><summary><b>${esc(name)}</b> <span class="n">${total}×</span></summary><ul class="list">${detail}</ul></details>` };
  });
  return rows.sort((a, b) => b.total - a.total).map(r => r.html).join('');
}

function interfacePanel(f) {
  const owner = N.get(f.owner);
  const t = tabs(['specification', 'users', 'design', 'findings']);
  const own = D.findings.filter(x => x.subjects.includes('if:' + f.id));
  let body = '';
  if (panelTab === 'specification') {
    const pct = f.items.length ? Math.round(100 * f.designed / f.items.length) : 0;
    body += f.items.length ? `<p>${f.designed} of ${f.items.length} items are defined in the design.</p><div class="bar-meter"><i style="width:${pct}%"></i></div>` : '<p>No code for it yet.</p>';
    if (f.note) body += `<p>${inlineMd(f.note)}</p>`;
    body += '<table class="spec">';
    for (const row of f.spec) {
      const i = itemIndex.get(row.item);
      const it = items[i];
      const designed = row.entries.length > 0;
      body += `<tr class="item"><td class="st">${designed ? '<span class="same">✓</span>' : '<span class="missing" title="not in the design">✗</span>'}</td><td><a data-item="${i}">${esc(it.n)}</a> <span class="chip">${esc(KIND_WORD[it.k] || it.k)}</span></td></tr>`;
      if (!designed) body += `<tr><td></td><td><code class="code-side">${highlight(it.s || it.n)}</code></td></tr>`;
      for (const e of row.entries) {
        const doc = D.docItems[e.doc];
        if (doc.kind === 'fn') {
          body += `<tr><td class="st"><span class="${e.same ? 'same' : 'differs'}">${e.same ? '✓' : '≠'}</span></td><td><code class="doc-side">${highlight(doc.signature)}</code>${e.same ? '' : `<code class="code-side">${highlight(it.s)}</code>`}</td></tr>`;
        }
        for (const m of e.members) body += memberRow(m);
      }
      for (const m of row.extra) body += memberRow(m);
    }
    body += '</table>';
  } else if (panelTab === 'users') {
    body += f.uses.length ? f.uses.map(u => `<details><summary><a data-go="${esc(u.consumer)}">${esc(N.get(u.consumer)?.name)}</a> <span class="n">${u.count}×</span></summary><ul class="list">${u.items.map(([id, n]) => `<li><a data-item="${itemIndex.get(id)}">${esc(items[itemIndex.get(id)].n)}</a><span class="n">${n}×</span></li>`).join('')}</ul></details>`).join('') : '<p>No code uses it yet.</p>';
    if (f.consumers.length) body += `<h3>Declared users</h3><p>${f.consumers.map(c => `<a data-go="${esc(c)}">${esc(N.get(c)?.name)}</a>`).join(', ')}</p>`;
  } else if (panelTab === 'design') {
    body += f.doc.length ? f.doc.map(s => `<h3>${sectionLink(s)}</h3><div class="doc">${md(D.sections[s].text)}</div>`).join('') : '<p>No design section.</p>';
  } else body += findingsHtml(own);
  return `<div class="crumbs"><a data-go="${esc(owner.id)}">${esc(owner.name)}</a></div><h2>${esc(f.name)}</h2>${chips('<span class="chip">interface</span>', `<span class="chip ${esc(f.status)}">${esc(f.status)}</span>`, f.shared ? '<span class="chip" title="Types every side names: their uses are listed under Users, not drawn">shared</span>' : '', own.length ? `<span class="chip warning">${own.length} finding(s)</span>` : '')}
    <p class="links"><a class="go" data-zoom-port="${esc(f.id)}">Zoom to it</a></p>${t}${body}`;
}
function memberRow(m) {
  const mark = { same: '✓', differs: '≠', missing: '✗', 'not-in-doc': '+' }[m.status];
  const title = { same: 'as designed', differs: 'differs from the design', missing: 'in the design, not in the code', 'not-in-doc': 'in the code, not in the design' }[m.status];
  const i = m.code ? itemIndex.get(m.code) : null;
  let sides = '';
  if (m.doc != null && m.status !== 'same') sides += `<code class="doc-side">${highlight(m.doc)}</code>`;
  if (m.code_signature) sides += `<code class="${m.status === 'same' ? '' : 'code-side'}">${highlight(m.code_signature)}</code>`;
  else if (m.doc != null && m.status === 'same') sides += `<code>${highlight(m.doc)}</code>`;
  return `<tr><td class="st"><span class="${esc(m.status)}" title="${esc(title)}">${mark}</span></td><td>${i != null ? `<a data-item="${i}">${esc(m.name)}</a>` : esc(m.name)} ${sides}</td></tr>`;
}

function edgePanel(e) {
  if (!e) return '<p class="empty">That arrow is gone.</p>';
  const what = edgeTip(e);
  let body = `<p>${what}</p>`;
  if (e.refs.length) body += `<h3>References</h3>${refTable(e.refs)}`;
  if (e.count > e.refs.length && e.refs.length) body += `<p>First ${e.refs.length} shown.</p>`;
  return `<h2>${esc(nodeName(e.s))} → ${esc(nodeName(e.t))}</h2>${chips(`<span class="chip">${esc(e.cls)}</span>`)}${body}`;
}
function refTable(refs) {
  return `<ul class="list">${refs.map(r => {
    const [s, t, k, n, line] = D.refs[r];
    const target = t >= 0 ? `<a data-item="${t}">${esc(itemLabel(t))}</a>` : esc(D.externals[-1 - t].slice(4));
    return `<li><a data-item="${s}">${esc(itemLabel(s))}</a> → ${target} <span class="chip">${esc(D.meta.refKinds[k])}</span><span class="n"><a data-src="${s}" data-line="${line}">${esc(items[s].f.split('/').pop())}:${line}</a>${n > 1 ? ' ×' + n : ''}</span></li>`;
  }).join('')}</ul>`;
}

function findingPanel(f) {
  const rule = D.meta.rules[f.rule];
  let body = `<p>${inlineMd(f.message)}</p><p><span class="chip ${esc(f.severity)}">${esc(f.severity)}</span> <b>${esc(f.rule)}</b>: ${esc(rule?.text || '')}</p>`;
  const subjects = f.subjects.map(s => {
    if (s.startsWith('code:')) { const i = itemIndex.get(s.slice(5)); return i === undefined ? '' : `<li><a data-item="${i}">${esc(itemLabel(i))}</a> <span class="n">${esc(items[i].k)}</span></li>`; }
    if (s.startsWith('if:')) { const x = ifaces.get(s.slice(3)); return x ? `<li><a data-port="${esc(x.id)}">${esc(x.name)}</a> <span class="n">interface</span></li>` : ''; }
    if (s.startsWith('sec:')) return `<li>${sectionLink(s.slice(4))} <span class="n">design</span></li>`;
    return N.has(s) ? `<li><a data-go="${esc(s)}">${esc(N.get(s).name)}</a> <span class="n">${esc(N.get(s).kind)}</span></li>` : '';
  }).join('');
  if (subjects) body += `<h3>About</h3><ul class="list">${subjects}</ul>`;
  if (f.evidence.length) {
    body += '<h3>Where</h3>';
    for (const ev of f.evidence.slice(0, 12)) {
      if (ev.doc) body += `<p><b>Design</b>, line ${ev.line}</p>${docLines(ev.line)}`;
      else if (ev.source) body += `<p><a data-item="${itemIndex.get(ev.source)}">${esc(itemLabel(itemIndex.get(ev.source)))}</a> → ${ev.target.startsWith('ext:') ? esc(ev.target.slice(4)) : `<a data-item="${itemIndex.get(ev.target)}">${esc(itemLabel(itemIndex.get(ev.target)))}</a>`} <span class="chip">${esc(ev.kind)}</span></p>${sourceHtml(ev.file, ev.line, ev.line, 3)}`;
      else if (ev.file) body += `<p><code>${esc(ev.file)}${ev.line ? ':' + ev.line : ''}</code></p>${ev.line ? sourceHtml(ev.file, ev.line, ev.line, 3) : ''}`;
    }
    if (f.evidence.length > 12) body += `<p>${f.evidence.length - 12} more places.</p>`;
  }
  return `<h2>Finding</h2>${body}`;
}

function sectionPanel(id) {
  const s = D.sections[id];
  if (!s) return '';
  const owners = D.nodes.filter(n => n.doc === id);
  const faces = D.interfaces.filter(f => f.doc.includes(id));
  const blocks = D.docItems.filter(d => d.section === id);
  let body = `<div class="doc">${md(s.text)}</div>`;
  if (owners.length || faces.length) body = `<p>${owners.map(n => `<a data-go="${esc(n.id)}">${esc(n.name)}</a>`).concat(faces.map(f => `<a data-port="${esc(f.id)}">${esc(f.name)}</a>`)).join(' · ')}</p>` + body;
  if (blocks.length) body += `<h3>Matched in the code</h3><ul class="list">${blocks.map(b => `<li><code>${esc(b.kind)} ${esc(b.name)}</code><span class="n">${b.code ? `<a data-item="${itemIndex.get(b.code)}">in the code</a>` : 'not in the code'}</span></li>`).join('')}</ul>`;
  return `<div class="crumbs">${esc(D.meta.documents[s.doc]?.title || s.doc)}</div><h2>${s.number ? esc(s.number) + '. ' : ''}${esc(s.title)}</h2>${chips(s.todo ? '<span class="chip todo">TODO</span>' : '')}${body}`;
}

function changeHtml(c) {
  if (c.change === 'added') return `<p><span class="chip designed">added</span></p><pre class="diff-add">${highlight(c.after)}</pre>`;
  if (c.change === 'removed') return `<p><span class="chip error">removed</span></p><pre class="diff-del">${highlight(c.before)}</pre>`;
  return `<p><span class="chip warning">changed</span></p><pre class="diff-del">${highlight(c.before)}</pre><pre class="diff-add">${highlight(c.after)}</pre>`;
}
function changePanel(n) {
  const c = D.changes[n];
  const i = itemIndex.get(c.id);
  return `<h2>${esc(c.id.split('::').slice(-2).join('::'))}</h2><p>Interface <a data-port="${esc(c.interface)}">${esc(ifaces.get(c.interface)?.name || c.interface)}</a>${i !== undefined ? ` · <a data-item="${i}">the item</a>` : ''}</p>${changeHtml(c)}`;
}

// Source with line numbers, the item's lines marked.
function sourceHtml(file, from, to, context = null) {
  const text = D.files[file];
  if (!text) return `<p><code>${esc(file)}</code> is not in the map.</p>`;
  const lines = text.split('\n');
  const a = context == null ? 1 : Math.max(1, from - context);
  const b = context == null ? lines.length : Math.min(lines.length, to + context);
  let out = `<p><a href="${esc(fileUrl(file, from))}"><code>${esc(file)}:${from}</code></a></p><div class="src">`;
  for (let k = a; k <= b; k++) out += `<div class="${k >= from && k <= to ? 'hl' : ''}"><span class="ln">${k}</span>${highlight(lines[k - 1])}</div>`;
  return out + '</div>';
}
function docLines(line) {
  const key = D.meta.design;
  for (const s of Object.values(D.sections)) {
    if (s.doc === key && line >= s.line && line <= s.end) {
      const lines = s.text.split('\n');
      const k = line - s.line - 1;
      return `<pre>${esc(lines.slice(Math.max(0, k - 1), k + 4).join('\n'))}</pre>`;
    }
  }
  return '';
}
function fileUrl(file, line) {
  const path = file.startsWith('/') ? file : `${D.meta.workspace}/${file}`;
  return `vscode://file${path}:${line || 1}`;
}

// ---------------------------------------------------------------------------------------------
// Text: Rust highlighting and a small Markdown renderer

const RUST_KEYWORDS = new Set('as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while'.split(' '));
function highlight(code) {
  if (!code) return '';
  const re = /(\/\/.*$)|("(?:[^"\\]|\\.)*")|('(?:[^'\\]|\\.)')|('[a-z_]+)|\b([A-Z][A-Za-z0-9_]*)\b|\b([a-z_][a-z0-9_]*)\b|(\b\d[\d_]*(?:\.\d+)?\b)/gm;
  let out = '', last = 0, m;
  while ((m = re.exec(code))) {
    out += esc(code.slice(last, m.index));
    const [t] = m;
    if (m[1]) out += `<span class="tok-c">${esc(t)}</span>`;
    else if (m[2] || m[3]) out += `<span class="tok-s">${esc(t)}</span>`;
    else if (m[4]) out += `<span class="tok-l">${esc(t)}</span>`;
    else if (m[5]) out += RUST_KEYWORDS.has(t) ? `<span class="tok-k">${t}</span>` : `<span class="tok-t">${esc(t)}</span>`;
    else if (m[6]) out += RUST_KEYWORDS.has(t) ? `<span class="tok-k">${t}</span>` : esc(t);
    else out += `<span class="tok-n">${esc(t)}</span>`;
    last = m.index + t.length;
  }
  return out + esc(code.slice(last));
}
function inlineMd(s) {
  let out = esc(s);
  out = out.replace(/`([^`]+)`/g, (_, c) => `<code>${c}</code>`);
  out = out.replace(/\*\*([^*]+)\*\*/g, '<b>$1</b>').replace(/(^|[^*])\*([^*]+)\*/g, '$1<i>$2</i>');
  out = out.replace(/!\[([^\]]*)\]\([^)]*\)/g, '<i>(figure $1)</i>');
  out = out.replace(/\[([^\]]+)\]\((https?:[^)]+)\)/g, '<a href="$2">$1</a>');
  return out;
}
function md(text) {
  const lines = String(text || '').split('\n');
  let out = '', k = 0;
  const para = [];
  const flush = () => { if (para.length) { out += `<p>${inlineMd(para.join(' '))}</p>`; para.length = 0; } };
  while (k < lines.length) {
    const line = lines[k];
    const fence = line.match(/^\s*(```+|~~~+)\s*(\S*)/);
    if (fence) {
      flush();
      const body = [];
      k++;
      while (k < lines.length && !lines[k].trim().startsWith(fence[1])) body.push(lines[k++]);
      k++;
      const code = body.join('\n');
      out += `<pre>${fence[2] === 'rust' || !fence[2] ? highlight(code) : esc(code)}</pre>`;
      continue;
    }
    const heading = line.match(/^(#{1,6})\s+(.*)$/);
    if (heading) { flush(); out += `<h4>${inlineMd(heading[2])}</h4>`; k++; continue; }
    if (/^\s*\|/.test(line) && /^\s*\|[\s:|-]+\|\s*$/.test(lines[k + 1] || '')) {
      flush();
      const cells = l => l.trim().replace(/^\||\|$/g, '').split('|').map(c => c.trim());
      const header = cells(line);
      k += 2;
      let rows = '';
      while (k < lines.length && /^\s*\|/.test(lines[k])) rows += `<tr>${cells(lines[k++]).map(c => `<td>${inlineMd(c)}</td>`).join('')}</tr>`;
      out += `<table><thead><tr>${header.map(c => `<th>${inlineMd(c)}</th>`).join('')}</tr></thead><tbody>${rows}</tbody></table>`;
      continue;
    }
    const bullet = line.match(/^(\s*)([-*]|\d+\.)\s+(.*)$/);
    if (bullet) {
      flush();
      const ordered = /\d/.test(bullet[2]);
      let list = '';
      while (k < lines.length) {
        const b = lines[k].match(/^(\s*)([-*]|\d+\.)\s+(.*)$/);
        if (!b) break;
        let item = b[3];
        k++;
        while (k < lines.length && /^\s{2,}\S/.test(lines[k]) && !/^\s*([-*]|\d+\.)\s/.test(lines[k])) item += ' ' + lines[k++].trim();
        list += `<li>${inlineMd(item)}</li>`;
      }
      out += ordered ? `<ol>${list}</ol>` : `<ul>${list}</ul>`;
      continue;
    }
    if (!line.trim()) { flush(); k++; continue; }
    para.push(line.trim());
    k++;
  }
  flush();
  return out;
}

// Links inside the panel and the left side.
function onLink(ev) {
  const a = ev.target.closest('[data-hide],[data-go],[data-item],[data-port],[data-section],[data-finding],[data-src],[data-toggle],[data-zoom],[data-zoom-port],[data-ptab],[data-change]');
  if (!a) return;
  ev.preventDefault();
  const d = a.dataset;
  if (d.ptab) { panelTab = d.ptab; renderPanel(); return; }
  if (d.hide) { setHidden([d.hide], true); return; }
  if (d.go) { panelTab = 'overview'; reveal(d.go); return; }
  if (d.toggle) { toggle(d.toggle); setTimeout(renderPanel, 50); return; }
  if (d.zoom) { const box = bounds([d.zoom]); if (box) zoomTo({ x: box.x - 40, y: box.y - 40, w: box.w + 80, h: box.h + 80 }); return; }
  if (d.zoomPort) { const box = bounds(['port:' + d.zoomPort]); if (box) zoomTo({ x: box.x - 200, y: box.y - 150, w: box.w + 400, h: box.h + 300 }, { max: 1.5 }); return; }
  if (d.item !== undefined && d.item !== '') { openItem(+d.item); return; }
  if (d.port) { panelTab = 'specification'; const f = ifaces.get(d.port); revealPort(f); return; }
  if (d.section) { selection = { type: 'section', id: d.section }; renderPanel(); return; }
  if (d.finding) { openFinding(D.findings[+d.finding]); return; }
  if (d.change !== undefined) { selection = { type: 'change', id: +d.change }; renderPanel(); revealItemQuiet(D.changes[+d.change].id); return; }
  if (d.src) { const i = +d.src; panelTab = 'source'; selection = { type: 'item', id: i }; renderPanel(); highlightLine(+d.line); }
}
function highlightLine(line) {
  const rows = $$('.src div', panel);
  rows.forEach(r => r.classList.toggle('hl', +r.querySelector('.ln')?.textContent === line));
  rows.find(r => r.classList.contains('hl'))?.scrollIntoView({ block: 'center' });
}
async function openItem(i) {
  const node = itemNode[i];
  panelTab = 'overview';
  if (node && N.get(node)?.item === i) { await reveal(node); return; }
  if (node) await reveal(node, { select: false });
  selection = { type: 'item', id: i };
  applySelectionFor(node);
  renderPanel();
}
function applySelectionFor(node) {
  applySelection();
  if (node) $(`[data-id="${cssEscape(node)}"]`, viewport)?.classList.add('sel');
}
async function revealPort(f) {
  unhideAround(f.owner);
  for (const a of ancestors(f.owner)) expanded.add(a);
  if (expandable(N.get(f.owner))) expanded.add(f.owner);
  await relayout();
  select({ type: 'port', id: f.id }, { zoom: true });
}
async function revealItemQuiet(id) {
  const i = itemIndex.get(id);
  if (i === undefined) return;
  const node = itemNode[i];
  if (node) { await reveal(node, { select: false }); applySelectionFor(node); }
}
async function openFinding(f) {
  selection = { type: 'finding', id: f.n };
  renderPanel();
  // The most specific subject: an item before a part, a part before an interface.
  const rank = x => (x.startsWith('code:') ? 0 : x.startsWith('if:') ? 2 : 1);
  const first = [...f.subjects].sort((a, b) => rank(a) - rank(b)).map(subjectNode).find(Boolean);
  if (first) {
    await reveal(first, { select: false });
    applySelectionFor(first);
    const box = bounds([first]);
    if (box) zoomTo({ x: box.x - 60, y: box.y - 60, w: box.w + 120, h: box.h + 120 }, { max: 1.1 });
  }
}
panel.addEventListener('click', onLink);
$('#left').addEventListener('click', onLink);

// ---------------------------------------------------------------------------------------------
// Left side: outline, checks, changes

function renderOutline() {
  const item = n => {
    const faces = interfacesOf(n.id);
    const kids = n.children.filter(c => c.model);
    const open = n.depth < 1;
    const dot = `<span class="dot ${esc(n.status)}"></span>`;
    let html = `<li><div data-outline="${esc(n.id)}"><button class="tw" aria-label="open">${kids.length || faces.length ? (open ? '▾' : '▸') : ''}</button>${dot}<span>${esc(n.name)}</span><span class="cnt" data-count="${esc(n.id)}"></span><button class="eye" title="Hide or show this box">hide</button></div>`;
    if (kids.length || faces.length) {
      html += `<ul ${open ? '' : 'hidden'}>`;
      html += faces.map(f => `<li><div data-port="${esc(f.id)}"><span class="tw"></span><span class="iface-dot"></span><span>${esc(f.name)}</span><span class="cnt"><span class="chip ${esc(f.status)}">${f.designed}/${f.items.length}</span></span></div></li>`).join('');
      html += kids.map(item).join('');
      html += '</ul>';
    }
    return html + '</li>';
  };
  $('#outline').innerHTML = `<ul class="tree">${roots.filter(r => r.model).map(item).join('')}</ul>`;
  $('#outline').addEventListener('click', ev => {
    const tw = ev.target.closest('.tw');
    const row = ev.target.closest('[data-outline]');
    const eye = ev.target.closest('.eye');
    if (eye && row) {
      ev.stopPropagation();
      setHidden([row.dataset.outline], !hiddenBoxes.has(row.dataset.outline));
      return;
    }
    if (tw && row) {
      const ul = row.parentNode.querySelector(':scope > ul');
      if (ul) { ul.hidden = !ul.hidden; tw.textContent = ul.hidden ? '▸' : '▾'; }
      ev.stopPropagation();
      return;
    }
    if (row) { panelTab = 'overview'; reveal(row.dataset.outline); }
  });
}
function renderOutlineMarks() {
  for (const row of $$('[data-outline]')) row.classList.toggle('sel', selection?.type === 'node' && selection.id === row.dataset.outline);
  for (const c of $$('[data-count]')) {
    const n = N.get(c.dataset.count);
    const b = n ? badgeFor(n, false) : null;
    c.innerHTML = b ? `<span class="chip ${b.severity}">${b.count}</span>` : '';
  }
}

const checkFilter = Object.assign({ error: true, warning: true, info: false }, store.get('checkFilter', {}));
function renderChecks() {
  const byRule = new Map();
  for (const f of D.findings) if (checkFilter[f.severity]) push(byRule, f.rule, f);
  const rules = Object.keys(D.meta.rules).filter(r => byRule.has(r));
  rules.sort((a, b) => SEV.indexOf(D.meta.rules[a].severity) - SEV.indexOf(D.meta.rules[b].severity));
  const total = SEV.map(s => D.findings.filter(f => f.severity === s).length);
  $('#checks').innerHTML = `<div class="filters">${SEV.map((s, k) => `<label><input type="checkbox" data-sev="${s}" ${checkFilter[s] ? 'checked' : ''}> <span class="chip ${s}">${total[k]} ${s === 'info' ? 'notes' : s + 's'}</span></label>`).join('')}</div>` +
    (rules.length ? rules.map(r => `<div class="rule"><h3><span class="chip ${D.meta.rules[r].severity}">${byRule.get(r).length}</span> ${esc(r)}</h3><div class="txt">${esc(D.meta.rules[r].text)}</div>${byRule.get(r).map(f => `<div class="finding ${f.severity}" data-finding="${f.n}">${inlineMd(f.message)}${f.evidence.length ? `<div class="ev">${f.evidence.length} place(s)</div>` : ''}</div>`).join('')}</div>`).join('') : '<p>Nothing to show.</p>');
  $('#checks-count').textContent = total[0] + total[1] ? `(${total[0] + total[1]})` : '';
  const button = $('#checks-button');
  button.innerHTML = `Checks ${total[0] ? `<span class="chip error">${total[0]}</span>` : ''} ${total[1] ? `<span class="chip warning">${total[1]}</span>` : ''}`;
}
$('#checks').addEventListener('change', ev => {
  const s = ev.target.dataset.sev;
  if (!s) return;
  checkFilter[s] = ev.target.checked;
  store.set('checkFilter', checkFilter);
  renderChecks();
  if (current) draw(null);
});
function renderChanges() {
  const list = D.changes;
  $('#changes-count').textContent = list.length ? `(${list.length})` : '';
  if (!D.meta.baseline) { $('#changes').innerHTML = '<p>No baseline yet. <code>./build.py --accept</code> records the interfaces as they are; later builds list what changed since.</p>'; return; }
  if (!list.length) { $('#changes').innerHTML = `<p>No interface changed since the baseline of ${esc(D.meta.baseline)}.</p>`; return; }
  const byFace = new Map();
  list.forEach((c, n) => push(byFace, c.interface, n));
  $('#changes').innerHTML = `<p>Since the baseline of ${esc(D.meta.baseline)}:</p>` + [...byFace.entries()].map(([face, ns]) => `<div class="rule"><h3>${esc(ifaces.get(face)?.name || face)}</h3>${ns.map(n => {
    const c = list[n];
    return `<div class="finding ${c.change === 'removed' ? 'error' : c.change === 'changed' ? 'warning' : 'info'}" data-change="${n}">${esc(c.change)}: <code>${esc(c.id.split('::').slice(-2).join('::'))}</code></div>`;
  }).join('')}</div>`).join('');
}
function showTab(name) {
  for (const b of $$('#left .tabs button')) b.setAttribute('aria-selected', String(b.dataset.tab === name));
  for (const p of ['outline', 'checks', 'changes']) $('#' + p).hidden = p !== name;
}
$('#left .tabs').addEventListener('click', ev => { const b = ev.target.closest('[data-tab]'); if (b) showTab(b.dataset.tab); });
$('#checks-button').addEventListener('click', () => {
  showTab('checks');
  if (getComputedStyle($('#left')).display === 'none') { selection = null; panel.innerHTML = `<h2>Checks</h2>${$('#checks').innerHTML}`; }
});

// ---------------------------------------------------------------------------------------------
// Search

let searchIndex = [];
function buildSearch() {
  for (const n of N.values()) if (n.model) searchIndex.push({ label: n.name, kind: n.kind, sub: (n.code || []).join(', '), go: () => reveal(n.id) });
  for (const f of D.interfaces) searchIndex.push({ label: f.name, kind: 'interface', sub: N.get(f.owner)?.name, go: () => { panelTab = 'specification'; revealPort(f); } });
  for (const it of items) {
    if (it.k === 'module' || it.k === 'crate' || it.k === 'target' || it.k === 'impl') continue;
    const label = MEMBER_KINDS.has(it.k) ? itemLabel(it.idx) : it.n;
    searchIndex.push({ label, kind: KIND_WORD[it.k] || it.k, k: it.k, sub: itemPath(it), test: it.t, go: () => openItem(it.idx) });
  }
  for (const [id, s] of Object.entries(D.sections)) searchIndex.push({ label: s.title, kind: 'section', sub: D.meta.documents[s.doc]?.title, go: () => { selection = { type: 'section', id }; renderPanel(); } });
}
function search(q) {
  const raw = q.trim();
  q = raw.toLowerCase();
  if (!q) return [];
  const scored = [];
  for (const e of searchIndex) {
    const l = e.label.toLowerCase();
    let score = -1;
    if (l === q) score = 100;
    else if (l.startsWith(q)) score = 80;
    else if (l.split(/[^a-z0-9]+/).some(w => w.startsWith(q))) score = 60;
    else if (l.includes(q)) score = 40;
    else if ((e.sub || '').toLowerCase().includes(q)) score = 20;
    if (score < 0) continue;
    if (e.label === raw) score += 10;
    if (TYPE_KINDS.has(e.k)) score += 3;
    if (e.test) score -= 15;
    if (e.kind === 'interface' || e.kind === 'part') score += 5;
    scored.push([score - l.length / 100, e]);
  }
  return scored.sort((a, b) => b[0] - a[0]).slice(0, 40).map(x => x[1]);
}
const input = $('#search'), results = $('#results');
let found = [], cursor = 0;
function showResults() {
  results.hidden = !found.length;
  results.innerHTML = found.map((e, k) => `<li role="option" aria-selected="${k === cursor}" data-k="${k}"><span class="k">${esc(e.kind)}</span><span>${esc(e.label)}</span><span class="s">${esc(e.sub || '')}</span></li>`).join('');
}
input.addEventListener('input', () => { found = search(input.value); cursor = 0; showResults(); });
input.addEventListener('keydown', ev => {
  if (ev.key === 'ArrowDown') { cursor = Math.min(found.length - 1, cursor + 1); showResults(); ev.preventDefault(); }
  else if (ev.key === 'ArrowUp') { cursor = Math.max(0, cursor - 1); showResults(); ev.preventDefault(); }
  else if (ev.key === 'Enter' && found[cursor]) { found[cursor].go(); results.hidden = true; input.blur(); }
  else if (ev.key === 'Escape') { results.hidden = true; input.blur(); }
});
results.addEventListener('pointerdown', ev => {
  const li = ev.target.closest('[data-k]');
  if (li) { ev.preventDefault(); found[+li.dataset.k].go(); results.hidden = true; input.blur(); }
});
input.addEventListener('blur', () => setTimeout(() => { results.hidden = true; }, 150));

// ---------------------------------------------------------------------------------------------
// Toolbar and keys

// The levels follow the model, not the nesting of modules: 1 the system's top boxes, 2 the parts,
// 3 the crates and components, 4 the code at the top of each crate, 9 everything.
function setDepth(depth) {
  expanded = new Set();
  shownCache = new Map();
  for (const n of N.values()) {
    if (!expandable(n)) continue;
    const modelKids = shownChildren(n).some(c => c.model);
    let open;
    if (depth >= 9) open = true;
    else if (!n.model) open = false;
    else if (depth === 2) open = n.depth === 0;
    else if (depth === 3) open = modelKids;
    else if (depth === 4) open = true;
    else open = false;
    if (open) expanded.add(n.id);
  }
  relayout().then(fit);
}
$$('[data-depth]').forEach(b => b.addEventListener('click', () => setDepth(+b.dataset.depth)));
$('#fit').addEventListener('click', fit);
$$('[data-view]').forEach(b => b.addEventListener('click', () => {
  if (opt.view === b.dataset.view) return;
  opt.view = b.dataset.view;
  syncOptions();
  relayout().then(fit);
}));
$('#show-hidden').addEventListener('click', () => setHidden([...hiddenBoxes], false));
$('#interface-view').addEventListener('click', () => {
  opt.interfaceOnly = !opt.interfaceOnly;
  syncOptions();
  relayout();
});
const viewButton = $('#view-button'), viewMenu = $('#view-menu');
viewButton.addEventListener('click', () => { viewMenu.hidden = !viewMenu.hidden; viewButton.setAttribute('aria-expanded', String(!viewMenu.hidden)); });
document.addEventListener('pointerdown', ev => { if (!ev.target.closest('.menu')) { viewMenu.hidden = true; viewButton.setAttribute('aria-expanded', 'false'); } });
const OPTION_BOXES = { tools: 'opt-tools', impl: 'opt-impl', internal: 'opt-internal', private: 'opt-private', tests: 'opt-tests', external: 'opt-external', auto: 'opt-auto', right: 'opt-right' };
function syncOptions() {
  for (const [k, id] of Object.entries(OPTION_BOXES)) $('#' + id).checked = !!opt[k];
  for (const r of $$('input[name=members]')) r.checked = r.value === opt.members;
  $('#interface-view').setAttribute('aria-pressed', String(opt.interfaceOnly));
  for (const b of $$('[data-view]')) b.setAttribute('aria-pressed', String(b.dataset.view === opt.view));
  hiddenCache.clear();
  store.set('options', opt);
}
viewMenu.addEventListener('change', ev => {
  const t = ev.target;
  if (t.name === 'members') opt.members = t.value;
  else for (const [k, id] of Object.entries(OPTION_BOXES)) if (t.id === id) opt[k] = t.checked;
  syncOptions();
  if (t.id !== 'opt-auto') relayout();
});
document.addEventListener('keydown', ev => {
  if (ev.target.closest('input, textarea')) return;
  if (ev.key === '/') { input.focus(); ev.preventDefault(); }
  else if (ev.key === 'f') fit();
  else if (ev.key === 'i') $('#interface-view').click();
  else if (ev.key === 'Escape') select(null);
  else if ((ev.key === '+' || ev.key === '=' || ev.key === '-') && current) {
    const [W, H] = size();
    const factor = ev.key === '-' ? 1 / 1.3 : 1.3;
    cam.x = W / 2 - (W / 2 - cam.x) * factor; cam.y = H / 2 - (H / 2 - cam.y) * factor; cam.k *= factor;
    applyCamera();
  } else if (ev.key === 'Enter' && selection?.type === 'node') toggle(selection.id);
  else if (ev.key === 'h' && selection?.type === 'node') setHidden([selection.id], true);
});
addEventListener('resize', () => applyCamera());
addEventListener('hashchange', () => { const id = location.hash.slice(1); if (N.has(id)) reveal(id); });
addEventListener('claude:export', e => e.detail.setRows('#checks', D.findings.map(f => ({ Severity: f.severity, Rule: f.rule, Finding: f.message }))));

// ---------------------------------------------------------------------------------------------
// Start

(async () => {
  try {
    D = await load();
  } catch (error) {
    $('#stamp').textContent = 'Could not load the map: ' + error.message;
    return;
  }
  buildIndexes();
  document.title = `${D.meta.title}: architecture map`;
  $('#title').textContent = D.meta.title;
  const git = D.meta.git || {};
  const stale = D.meta.stale?.length ? ` <span class="warn">· ${D.meta.stale.length} file(s) changed while indexing: build again</span>` : '';
  $('#stamp').innerHTML = `Built ${esc(D.meta.built)} from <code>${esc(D.meta.workspace.split('/').slice(-1)[0])}</code>${git.commit ? ` @ ${esc(git.commit)}${git.dirty ? ' + uncommitted changes' : ''}` : ''} and ${Object.values(D.meta.documents).map(d => `“${esc(d.title)}”`).join(', ')}${stale}`;
  syncOptions();
  renderOutline();
  renderChecks();
  renderChanges();
  buildSearch();
  renderPanel();
  try { await document.fonts.ready; } catch { /* fallback fonts */ }
  widthCache.clear();
  elk = makeElk();
  hiddenBoxes = new Set(store.get('hidden', []).filter(id => N.has(id)));
  renderHiddenMarks();
  const saved = store.get('expanded', null);
  if (saved) expanded = new Set(saved.filter(id => N.has(id)));
  else for (const n of N.values()) if (n.depth < 1 && n.model && expandable(n)) expanded.add(n.id);
  await relayout();
  fit();
  const id = location.hash.slice(1);
  if (id && N.has(id)) reveal(id);
})();
}
