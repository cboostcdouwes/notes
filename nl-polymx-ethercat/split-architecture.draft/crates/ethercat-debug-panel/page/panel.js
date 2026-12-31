// The debug panel's page. Everything it shows comes from the machine's description, which the
// panel program hands over; no machine's names are written here.
'use strict';

// ---- small tools ----

const byId = (id) => document.getElementById(id);
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

/** An element: `props` are attributes, `class`, `text`, `data-*`, and `on<event>` listeners. */
function el(tag, props = {}, ...children) {
  const made = document.createElement(tag);
  for (const [key, value] of Object.entries(props)) {
    if (value === undefined || value === null || value === false) continue;
    if (key === 'class') made.className = value;
    else if (key === 'text') made.textContent = value;
    else if (key.startsWith('on')) made.addEventListener(key.slice(2), value);
    else made.setAttribute(key, value === true ? '' : value);
  }
  for (const child of children.flat(Infinity)) {
    if (child !== undefined && child !== null && child !== false) made.append(child);
  }
  return made;
}

const THIN = '\u202f';
const grouped = (text) => text.replace(/,/g, THIN);
// Adding 0 turns a negative zero, which a scale that counts the other way gives, into zero.
const whole = (number) => grouped((Math.round(number) + 0).toLocaleString('en-US'));
/** An integer of the machine, every digit of it: it has up to 64 bits, and this browser's numbers are exact to 53. */
const integerText = (integer) => grouped(BigInt(integer).toLocaleString('en-US'));
/** With how many decimals a value of this size is given. */
const decimalsFor = (size) => (size >= 1000 ? 1 : size >= 10 ? 2 : 3);
/** A measured value; a whole one has no decimals unless it is given them. */
function measured(number, decimals = Number.isInteger(number) ? 0 : decimalsFor(Math.abs(number))) {
  if (!decimals) return whole(number);
  number += 0;
  return grouped(number.toLocaleString('en-US', { minimumFractionDigits: decimals, maximumFractionDigits: decimals }));
}
/** A number as it was typed, with every decimal. */
const typed = (number) => (typeof number === 'bigint' ? integerText(number) : Number.isInteger(number) ? whole(number) : String(number));
const words = (name) => String(name).replace(/_/g, ' ');

/** Sets an element's text where it is another one: a text set anew is laid out anew. */
function say(made, text) {
  if (made.textContent !== text) made.textContent = text;
}
/** Says a reading in an element whose characters all have one width. It keeps the width of the
 *  longest one it had, so that what stands beside it stays where it is. */
function sayReading(made, text) {
  say(made, text);
  keepWide(made, text.length);
}
function keepWide(made, characters) {
  if (characters <= Number(made.dataset.keeps ?? 0)) return;
  made.dataset.keeps = characters;
  made.style.minWidth = `${characters}ch`;
}
/** Sets what the styles go by, where it is another one. */
function mark(made, key, value) {
  if (made.dataset[key] !== String(value)) made.dataset[key] = value;
}

// ---- what the page knows ----

const panel = {
  description: null,
  targets: new Map(),
  readings: new Map(),
  watchers: new Map(),
  /** The watchers of views that are not shown, which have something to update. */
  behind: new Set(),
  dirty: new Set(),
  drawing: false,
  page: null,
  /** Without the machine's server: every reading is one from before. */
  away: false,
  rate: null,
  standing: new Map(),
  pinned: [],
  shutGroups: new Set(),
  view: null,
  filter: '',
  activeOnly: false,
  inspected: null,
  inspectorScope: null,
  drawn: null,
  /** The commands collected to be given as one group, in their order; null while each is given at once. */
  collected: null,
  /** The levels this page commanded last, by target. */
  commanded: new Map(),
  /** When the log last took changes of a target. */
  changesLogged: new Map(),
};

/** A set of watchers that can be dropped together, when the part of the page they update goes.
 *  Those of a `view` update it only while it is shown, and once when it is shown again. */
function scope(view = null) {
  const dropped = [];
  return {
    watch(names, update) {
      const watcher = { view, update };
      for (const name of names) {
        if (!panel.watchers.has(name)) panel.watchers.set(name, new Set());
        panel.watchers.get(name).add(watcher);
        dropped.push(() => panel.watchers.get(name)?.delete(watcher));
      }
      dropped.push(() => panel.behind.delete(watcher));
      update();
    },
    drop() {
      dropped.splice(0).forEach((drop) => drop());
    },
  };
}
/** The watchers of the page's top, and of each view. */
const scopes = { top: scope(), schematic: scope('schematic'), targets: scope('targets'), ring: scope('ring') };
const pinnedScope = scope();

function touched(name) {
  panel.dirty.add(name);
  if (panel.drawing) return;
  panel.drawing = true;
  requestAnimationFrame(draw);
}

/** A frame that takes longer than this is a long one for this browser. */
const LONG_FRAME_MS = 16;

/** Draws what changed. After a long frame the page waits as long again before the next, so that
 *  a slow phone keeps half of its time for the readings and the clicks. */
function draw() {
  const began = performance.now();
  const updates = new Set();
  for (const name of panel.dirty) for (const watcher of panel.watchers.get(name) ?? []) updates.add(watcher);
  panel.dirty.clear();
  for (const watcher of updates) {
    if (watcher.view && watcher.view !== panel.view) panel.behind.add(watcher);
    else watcher.update();
  }
  // By the next task the browser has laid out and painted what was set here.
  setTimeout(() => {
    const took = performance.now() - began;
    setTimeout(() => {
      panel.drawing = false;
      if (panel.dirty.size) touched(panel.dirty.values().next().value);
    }, took > LONG_FRAME_MS ? took : 0);
  });
}

/** Brings the view that is shown now up to date with what changed while it was not. */
function catchUp() {
  for (const watcher of [...panel.behind].filter((one) => one.view === panel.view)) {
    panel.behind.delete(watcher);
    watcher.update();
  }
}

const reading = (name) => panel.readings.get(name);
const valueOf = (name) => reading(name)?.value ?? null;
const levelOf = (name) => valueOf(name)?.boolean;
/** The number a target reads, to compare and to draw with; an integer beyond 53 bits is rounded in it. Null for none. */
function numberOf(name) {
  const value = valueOf(name);
  if (value === null) return null;
  return 'integer' in value ? Number(value.integer) : value.float ?? null;
}
const part = (target, key) => `${target.name}.${panel.description.names.axis_part[key]}`;

/** `unseen`: nothing arrived yet. `never`: no exchange ever carried it. `stale` or `fresh`. */
function freshness(name) {
  const read = reading(name);
  if (!read) return 'unseen';
  if (read.freshAt === null || read.freshAt === undefined) return 'never';
  if (panel.away) return 'stale';
  return read.period - read.freshAt > 2 ? 'stale' : 'fresh';
}
const known = (name) => ['fresh', 'stale'].includes(freshness(name)) && valueOf(name) !== null;

/** Keeps the readings that arrived, has the page show what changed, and logs what the machine did. */
function took(readings) {
  const changed = [];
  for (const told of readings) {
    const before = panel.readings.get(told.target);
    const wasFresh = freshness(told.target);
    const same = before && JSON.stringify(before.value) === JSON.stringify(told.value);
    const changedAt = before && !same ? Date.now() : before?.changedAt ?? 0;
    panel.readings.set(told.target, { value: told.value, freshAt: told.fresh_at, period: told.period, changedAt });
    if (!same || freshness(told.target) !== wasFresh) touched(told.target);
    // What a target had never been read as is no change of it.
    if (!same && !['unseen', 'never'].includes(wasFresh)) changed.push(told.target);
  }
  changed.forEach(logMachine);
}

// What the person keeps in this browser for a machine: lists of names, under the machine's name.
const keptAs = (what) => `${what}:${panel.description.machine}`;
function kept(what) {
  try {
    const names = JSON.parse(localStorage.getItem(keptAs(what)));
    return Array.isArray(names) ? names.filter((name) => typeof name === 'string') : [];
  } catch {
    return [];
  }
}
function keep(what, names) {
  try { localStorage.setItem(keptAs(what), JSON.stringify(names)); } catch { /* a private window keeps nothing */ }
}

// How often this page takes a target's reading, in milliseconds between two of them: from the
// cycle's period, below which nothing changes, up to the interval at which the program sends
// every reading anyway. The person's pick is kept in this browser for the machine.
function offeredRates() {
  const description = panel.description;
  const [fastest, slowest] = [Math.max(1, Math.ceil(description.period_us / 1000)), description.at_most_every_ms_highest];
  const steps = [fastest, 20, 50, 100, 200, 500, slowest].filter((ms) => ms >= fastest && ms <= slowest);
  return [...new Set([...steps, description.at_most_every_ms])].sort((a, b) => a - b);
}
function keptRate() {
  try {
    const ms = Number(localStorage.getItem(keptAs('rate')));
    return offeredRates().includes(ms) ? ms : null;
  } catch {
    return null;
  }
}
/** Has the program send this page its readings at the page's rate. */
async function askRate() {
  if (panel.page === null) return;
  const answer = await ask('/api/rate', { page: panel.page, at_most_every_ms: panel.rate });
  if (answer.outcome === 'failed') logged(`readings every ${panel.rate} ms`, 'failed', inWords(answer));
}
function setRate(ms) {
  panel.rate = ms;
  try { localStorage.setItem(keptAs('rate'), String(ms)); } catch { /* a private window keeps nothing */ }
  askRate();
}
function buildRate() {
  panel.rate = keptRate() ?? panel.description.at_most_every_ms;
  byId('rate').replaceChildren(...offeredRates().map((ms) => el('option', { value: String(ms), text: `${ms} ms` })));
  byId('rate').value = String(panel.rate);
}

const isReadLevel = (target) => target.kind === 'boolean' && !target.writable;
const isWrittenLevel = (target) => target.kind === 'boolean' && target.writable;
const isCondition = (target) => isReadLevel(target) && target.virtual && target.device !== null;
const takesANumber = (target) => target.writable && ['integer', 'float'].includes(target.kind);
/** A number that was typed as the value a target of its kind takes. */
const givenAs = (target, number) => (target.kind === 'integer' ? { integer: String(number) } : { float: number });
const raised = (target) => isCondition(target) && levelOf(target.name) === true;
/** What the code a target reads means; undefined for a number that is no code, or one without a name. */
const meaningOf = (target) => target.codes.find((one) => one.code === numberOf(target.name))?.text;
/** A device tells it by a code, as a safety block its state. An axis's fault code is said with the axis. */
const isState = (target) => target.codes.length > 0 && !target.virtual && target.whole?.kind !== 'axis';

// ---- giving commands ----

/** Says beside a control what came of it. A function block named in it leads to the block's signals. */
function show(feedback, state, text, block = null) {
  if (!feedback) return;
  clearTimeout(feedback.fading);
  feedback.dataset.state = state;
  const at = block && signalsOf(block).length ? text.indexOf(block) : -1;
  if (at < 0) feedback.textContent = text;
  else {
    const signals = el('button', { class: 'link', type: 'button', text: block, title: 'Show its signals beside the view', onclick: () => inspectBlock(block) });
    feedback.replaceChildren(text.slice(0, at), signals, text.slice(at + block.length));
  }
  if (state === 'applied' || state === 'done') {
    feedback.fading = setTimeout(() => delete feedback.dataset.state, 2500);
  }
}

function inWords(result) {
  switch (result.outcome) {
    case 'applied': return `✓ applied in cycle ${whole(result.period)}`;
    case 'done': return '✓ done';
    case 'rejected': return `✗ rejected: ${result.why}`;
    case 'not_given': return `✗ not given: ${result.why}`;
    case 'aborted': return `✗ ${result.why}`;
    default: return `✗ ${result.why ?? 'no answer'}`;
  }
}

/** How long an answer is waited for, a command's and a device's object. What is not answered by
 *  then is given up: a request the browser still kept back is then never sent. */
const COMMAND_ANSWERED_WITHIN_MS = 3000;
const OBJECT_ANSWERED_WITHIN_MS = 15000;

/** Asks the panel program. `goes` says how: `within` milliseconds, `first` ahead of what the
 *  browser keeps back, and `until` a signal that gives it up. */
async function ask(path, body, { within = COMMAND_ANSWERED_WITHIN_MS, first = false, until = null } = {}) {
  const late = AbortSignal.timeout(within);
  try {
    const answer = await fetch(path, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(body),
      priority: first ? 'high' : 'low',
      signal: until ? AbortSignal.any([late, until]) : late,
    });
    return await answer.json();
  } catch {
    if (until?.aborted) return { outcome: 'failed', why: 'given up for a stop; it may have been carried out before it' };
    if (late.aborted) return { outcome: 'failed', why: `no answer within ${within / 1000} s; it may have been carried out` };
    return { outcome: 'failed', why: 'the panel program does not answer' };
  }
}

/** The commands of this page that have no answer yet, for a stop to give up. */
let unanswered = new AbortController();
const isStop = ({ value }) => value.axis_command === 'stop';

/** Gives a control's commands, or puts them with the others while a group is collected. A stop waits for no group. */
function give(commands, feedback, what) {
  if (!panel.collected || commands.some(isStop)) {
    giveNow(commands, [feedback], what);
    return;
  }
  panel.collected.push({ commands, feedback, what });
  show(feedback, 'pending', NOT_GIVEN_YET);
  logged(what, 'pending', NOT_GIVEN_YET);
  touched('collected');
}
const NOT_GIVEN_YET = 'collected for one group, not given yet';

/** Gives one group of commands, shows what came of it beside the controls and in the log. A stop
 *  goes ahead of what the browser keeps back, and nothing this page gave before it is sent after it. */
async function giveNow(commands, feedbacks, what) {
  const tell = (...came) => feedbacks.forEach((feedback) => show(feedback, ...came));
  tell('pending', 'given, waiting for its outcome…');
  for (const { target, value } of commands) if ('boolean' in value) panel.commanded.set(target, { level: value.boolean, at: Date.now() });
  const stops = commands.some(isStop);
  if (stops) {
    unanswered.abort();
    unanswered = new AbortController();
  }
  const result = await ask('/api/commands', { commands }, { first: stops, until: unanswered.signal });
  // Of a group, which of its commands the rejection is for.
  const rejected = commands.length > 1 ? commands[result.rejected_command] : undefined;
  const came = inWords(result) + (rejected ? ` (the command to ${rejected.target})` : '');
  tell(result.outcome, came, result.function_block);
  logged(what, result.outcome, came);
  return result;
}

/** Gives what was collected, in one period. What is not applied is collected again, to be changed or given again. */
async function giveCollected() {
  const group = panel.collected;
  panel.collected = [];
  touched('collected');
  const result = await giveNow(group.flatMap((one) => one.commands), group.map((one) => one.feedback), group.map((one) => one.what).join(', '));
  if (result.outcome !== 'applied') panel.collected = [...group, ...(panel.collected ?? [])];
  else if (!panel.collected?.length) panel.collected = null;
  touched('collected');
}

/** Starts to collect a group, or drops what was collected. */
function collect(on) {
  for (const { feedback } of panel.collected ?? []) delete feedback?.dataset.state;
  panel.collected = on ? [] : null;
  touched('collected');
}

function takeOut(collected) {
  delete collected.feedback?.dataset.state;
  panel.collected = panel.collected.filter((one) => one !== collected);
  touched('collected');
}

const WRONG_IN_VIEW_MS = 10000;
let lastWrongAt = 0;

function logged(what, state, came) {
  const now = new Date();
  const when = `${now.toLocaleTimeString('en-GB')}.${String(now.getMilliseconds()).padStart(3, '0')}`;
  const line = el('li', { 'data-state': state },
    el('span', { class: 'when', text: when }), el('span', { class: 'what', text: what }), el('span', { class: 'came', text: came }));
  const lines = byId('log-lines');
  lines.prepend(line);
  while (lines.childElementCount > 500) lines.lastElementChild.remove();
  // What went wrong stays the line that is always in view for a while, whatever the machine does after it.
  const last = byId('log-last');
  if (state === 'note' && now - lastWrongAt < WRONG_IN_VIEW_MS) return;
  if (!['applied', 'done', 'note', 'pending'].includes(state)) lastWrongAt = Number(now);
  last.textContent = `${what}   ${came}`;
  last.dataset.state = state;
  // While the drawing has the window the log is not on the screen.
  if (document.body.dataset.full && !['applied', 'note'].includes(state)) {
    notCarriedOut.textContent = last.textContent;
    notCarriedOut.hidden = false;
    clearTimeout(notCarriedOut.away);
    notCarriedOut.away = setTimeout(() => { notCarriedOut.hidden = true; }, 6000);
  }
}

/** What a change of a target is to the log: how it is said, and whether something is wrong.
 *  Null for one that is not logged: a reading, an input, a signal clients write. */
function happening(target) {
  const value = valueOf(target.name);
  if (isCondition(target)) {
    if (!value.boolean) return ['note', 'cleared'];
    const names = panel.description.names;
    const axis = target.name === `${target.whole?.name}.${names.axis_condition.drive_fault}` ? target.whole : null;
    const code = axis && panel.targets.get(part(axis, 'fault_code'));
    const number = code && known(code.name) ? numberOf(code.name) : 0;
    const meaning = number && meaningOf(code);
    return ['raised', `raised${number ? `: 0x${number.toString(16).toUpperCase()}${meaning ? ` ${meaning}` : ''}` : ''}`];
  }
  if (target.name === panel.description.names.bus.control_loss) return numberOf(target.name) ? ['raised', valueText(target)[0]] : ['note', 'in control'];
  if (isState(target)) return ['note', valueText(target)[0]];
  if (target.kind === 'axis') return value.axis === 'error' ? ['raised', 'in error'] : null;
  const level = value.boolean ? 'on' : 'off';
  if (isReadLevel(target) && target.virtual) return ['note', level];
  if (isWrittenLevel(target) && !target.virtual) return ['note', `switched ${level}, not from this page`];
  return null;
}

/** How long a level this page commanded may take until it reads so. */
const OWN_COMMAND_SHOWS_WITHIN_MS = 3000;
/** Of one target the log takes so many changes in so many milliseconds, and says when it leaves out the rest. */
const [CHANGES_LOGGED, CHANGES_LOGGED_WITHIN_MS] = [10, 10000];

/** Logs what the machine did, where it was not this page that commanded it. */
function logMachine(name) {
  const target = panel.targets.get(name);
  const happened = target && valueOf(name) && happening(target);
  if (!happened) return;
  const now = Date.now();
  const own = panel.commanded.get(name);
  if (panel.standing.has(name) || (own && own.level === levelOf(name) && now - own.at < OWN_COMMAND_SHOWS_WITHIN_MS)) return;
  const before = (panel.changesLogged.get(name) ?? []).filter((at) => now - at < CHANGES_LOGGED_WITHIN_MS);
  panel.changesLogged.set(name, [...before, now].slice(-CHANGES_LOGGED - 1));
  if (before.length > CHANGES_LOGGED) return;
  if (before.length === CHANGES_LOGGED) logged(name, 'note', 'changes all the time: its changes are left out until it does not');
  else logged(name, ...happened);
}

/** What was not carried out, over the drawing while it has the window, for a few seconds. */
const notCarriedOut = el('div', { class: 'not-carried-out', role: 'status', hidden: true });

// ---- moving an axis by pointing at where it is to go ----

const moveTo = (axis, position, feedback) =>
  give([{ target: axis.name, value: { axis_command: { move_to: { position } } } }], feedback, `${axis.name} ← move to ${measured(position)}`);

/** A position along a travel as a round number, as fine as one pixel of the travel tells apart, within the limits. */
function neat(position, perPixel, limits) {
  const fine = perPixel > 0 && Number.isFinite(perPixel) ? 10 ** Math.floor(Math.log10(perPixel)) : 1;
  // The digits a product of a power of ten leaves behind are cut off.
  const round = Number((Math.round(position / fine) * fine).toPrecision(12));
  return Math.min(limits.max, Math.max(limits.min, round));
}

/** The position a held pointer aims at, shown at the pointer. */
const aimedAt = el('div', { class: 'aimed-at', hidden: true });

/** A pointer that moved less than this many pixels on a shape of the drawing clicked it; further, it drags it. */
const DRAG_FROM_PX = 5;

/** A press on `handle` moves `axis` to the place that pointer is released at. The place is shown at
 *  the pointer while it is held; Esc gives the move up, and so does another finger put anywhere
 *  on the page. `begin(down)` gives the press's
 *  `place(event)`, the `feedback()` element its outcome is said in, and optionally `show(place or
 *  null)`; null where there is nothing to aim from. A pointer released within `clickWithin`
 *  pixels of where it went down is left to the click. */
function pointsTo(handle, axis, clickWithin, begin) {
  handle.dataset.aims = 'true';
  handle.addEventListener('pointerdown', (down) => {
    const press = down.button === 0 && down.isPrimary ? begin(down) : null;
    if (!press) return;
    const held = new AbortController();
    let dragged = false;
    const aim = (event) => {
      dragged ||= Math.hypot(event.clientX - down.clientX, event.clientY - down.clientY) >= clickWithin;
      if (!dragged) return null;
      const to = press.place(event);
      aimedAt.hidden = false;
      aimedAt.textContent = [measured(to), axis.unit].filter(Boolean).join(' ');
      aimedAt.style.left = `${event.clientX}px`;
      aimedAt.style.top = `${event.clientY}px`;
      press.show?.(to);
      return to;
    };
    const over = () => {
      held.abort();
      aimedAt.hidden = true;
      press.show?.(null);
      if (!dragged) return;
      // The click that ends a drag picks nothing.
      const unpicked = (click) => click.stopImmediatePropagation();
      handle.addEventListener('click', unpicked, { capture: true, once: true });
      setTimeout(() => handle.removeEventListener('click', unpicked, true));
    };
    const holds = (event) => event.pointerId === down.pointerId;
    document.addEventListener('pointermove', (move) => holds(move) && aim(move), { signal: held.signal });
    document.addEventListener('pointercancel', (cancel) => holds(cancel) && over(), { signal: held.signal });
    document.addEventListener('pointerdown', (other) => holds(other) || over(), { signal: held.signal, capture: true });
    document.addEventListener('pointerup', (up) => {
      if (!holds(up)) return;
      const to = aim(up);
      over();
      if (to !== null) moveTo(axis, to, press.feedback());
    }, { signal: held.signal });
    document.addEventListener('keydown', (key) => {
      if (key.key !== 'Escape') return;
      key.stopPropagation();
      over();
    }, { signal: held.signal, capture: true });
    aim(down);
  });
}

// ---- pieces of a target ----

function lamp(scoped, target) {
  const made = el('span', { class: 'lamp', role: 'img' });
  scoped.watch([target.name], () => {
    const level = !known(target.name) ? 'unknown' : !levelOf(target.name) ? 'off' : isCondition(target) ? 'raised' : 'on';
    if (made.dataset.level === level) return;
    made.dataset.level = level;
    made.setAttribute('aria-label', level);
  });
  return made;
}

/** What the target reads, its unit, and of a code its number: the text is then what the code means. */
function valueText(target) {
  const value = valueOf(target.name);
  if (!known(target.name)) return null;
  if ('boolean' in value) return [value.boolean ? 'on' : 'off', null];
  if ('integer' in value) {
    const meaning = meaningOf(target);
    return meaning ? [meaning, null, value.integer] : [integerText(value.integer), unitWords(target.unit)];
  }
  if ('float' in value) {
    if (value.float === null) return ['none', null];
    // As many decimals from one reading to the next, for the largest the target can be or was.
    target.hasFractions ||= !Number.isInteger(value.float);
    target.largest = Math.max(target.largest ?? Math.max(0, ...endsOf(target).map(Math.abs)), Math.abs(value.float));
    return [measured(value.float, target.hasFractions ? decimalsFor(target.largest) : 0), unitWords(target.unit)];
  }
  if ('axis' in value) return [words(value.axis), null];
  return null;
}

// A unit that starts with a number is a scale of the value: "12 × 0.1 %" reads as one number, "12 0.1 %" as two.
function unitWords(unit) {
  return unit && /^\d/.test(unit) ? `× ${unit}` : unit;
}

/** A value that stood for this long and then changes is marked for a moment. One that changes all
 *  the time is not: its mark would never go. */
const STOOD_FOR_MS = 1500;

/** The lowest and the highest a target can read, where they are stated: its limits, or its axis's
 *  for that part of it. Without a lowest it goes as far the other way as the highest. */
function endsOf(target) {
  const { min, max } = target.limits.value ?? target.whole?.limits[nameUnder(target)] ?? {};
  if (typeof max !== 'number') return [];
  return [typeof min === 'number' ? min : -max, max];
}
/** How many characters a reading of the target takes at most; 0 where its limits do not say. */
function charactersOf(target) {
  const ends = endsOf(target);
  const decimals = target.kind === 'float' ? decimalsFor(Math.max(0, ...ends.map(Math.abs))) : 0;
  return Math.max(0, ...ends.map((end) => measured(end, decimals).length));
}

/** The target's value as text that keeps its place: unit beside it, a mark where it is not fresh. */
function liveValue(scoped, target) {
  const number = el('span', { class: 'reading' });
  const unit = el('span', { class: 'unit' });
  const made = el('span', { class: 'w-value' }, number, unit);
  made.addEventListener('animationend', () => made.classList.remove('changed'));
  keepWide(number, charactersOf(target));
  let shown = null;
  let since = 0;
  scoped.watch([target.name], () => {
    const text = valueText(target);
    mark(made, 'known', text !== null);
    say(unit, text?.[1] ?? '');
    if ((text?.[2] ?? '') !== made.title) made.title = text?.[2] ?? '';
    if (!text) {
      say(number, freshness(target.name) === 'never' ? 'never read' : '—');
      return;
    }
    if (text[0] === shown) return;
    const now = performance.now();
    // The first value takes the place of none.
    if (shown !== null && now - since > STOOD_FOR_MS) made.classList.add('changed');
    // What a code means is as long as it is: the place of the longest is not kept.
    if (text[2]) say(number, text[0]); else sayReading(number, text[0]);
    [shown, since] = [text[0], now];
  });
  return made;
}

function staleTag(scoped, names, root) {
  const tag = el('span', { class: 'tag', 'data-kind': 'stale', hidden: true, text: 'stale', title: 'No exchange with the ring carried this in the last cycles: it is the last value that did.' });
  scoped.watch(names, () => {
    const worst = names.some((name) => freshness(name) === 'stale') ? 'stale' : 'fresh';
    mark(root, 'fresh', worst);
    tag.hidden = worst !== 'stale';
  });
  return tag;
}

/** A part's name without its whole's, when it starts with it; null when it does not. */
function nameUnder(target) {
  const start = target.whole ? `${target.whole.name}.` : null;
  return start && target.name.startsWith(start) ? target.name.slice(start.length) : null;
}

function shortName(target) {
  const short = nameUnder(target);
  if (short === null) return el('span', { class: 'w-name', text: target.name });
  return el('span', { class: 'w-name' }, el('span', { class: 'of', text: '.' }), short);
}

/** Every target folded under this one, at any depth. */
const below = (target) => target.parts.flatMap((one) => [one, ...below(one)]);

/** The target of the list this one is folded under, or itself. */
function topOf(target) {
  let top = target;
  while (top.whole) top = top.whole;
  return top;
}

/** A part with a widget of its own, folded shut under its whole: an axis, or one with parts of its own. */
const isFolded = (part) => part.kind === 'axis' || part.parts.length > 0;

/** The nearest target, from this one upward, that has a widget of its own. */
function widgetOwner(target) {
  let owner = target;
  while (owner.whole && !isFolded(owner)) owner = owner.whole;
  return owner;
}

function limitsHint(limits) {
  if (!limits || (limits.min === null && limits.max === null)) return null;
  const low = limits.min === null ? '−∞' : measured(limits.min);
  const high = limits.max === null ? '∞' : measured(limits.max);
  return `${low} … ${high}`;
}

/** A field for a number, which is a float unless `kind` says that it is an integer. */
function numberField(limits, label, kind = 'float') {
  const typing = kind === 'integer' ? { step: 1, inputmode: 'numeric' } : { step: 'any', inputmode: 'decimal' };
  return el('input', {
    class: 'num', type: 'number', 'data-takes': kind, ...typing, 'aria-label': label,
    min: limits?.min ?? undefined, max: limits?.max ?? undefined, disabled: !panel.description.may_command,
  });
}

/** The number typed in a field: of an integer a BigInt, which has all its digits. */
const typedIn = (field) => (field.dataset.takes === 'integer' ? BigInt(field.value) : Number(field.value));

/** Why what is typed in a field cannot be sent, in words; null when it can. */
function notSendable(field) {
  if (field.value === '') return field.validity.badInput ? 'that is not a number' : 'type a number first';
  if (field.dataset.takes === 'integer' && !/^-?\d+$/.test(field.value)) return 'it takes an integer, digits only';
  const number = typedIn(field);
  if (typeof number === 'bigint' && BigInt.asIntN(64, number) !== number) return 'an integer has 64 bits at most';
  if (number === Infinity || number === -Infinity) return 'that is not a number';
  const low = field.min === '' ? null : Number(field.min);
  const high = field.max === '' ? null : Number(field.max);
  if ((low !== null && number < low) || (high !== null && number > high)) {
    return `${typed(number)} is outside ${limitsHint({ min: low, max: high })}`;
  }
  return null;
}

/** A field with a button that gives what is typed; Enter gives it too. What cannot be sent is said beside it. */
function giving(field, button, feedback, act) {
  const run = () => {
    const why = notSendable(field);
    field.setAttribute('aria-invalid', String(why !== null));
    if (why) {
      show(feedback, 'not_given', `✗ not sent: ${why}`);
      return;
    }
    act(typedIn(field));
  };
  button.addEventListener('click', run);
  field.addEventListener('keydown', (event) => event.key === 'Enter' && run());
  field.addEventListener('input', () => field.removeAttribute('aria-invalid'));
}

// ---- a level that toggles by itself ----

/** The interval a level toggles at where the person gave none. */
const TOGGLE_EVERY_MS = 100;

/** Has the program toggle a level at an interval for this page; 0 stops it. */
async function setToggling(target, every_ms, feedback) {
  const before = panel.standing.get(target.name);
  // Before the answer: the program may tell what came of the first toggle ahead of it.
  if (every_ms) panel.standing.set(target.name, { every_ms, applied: null });
  const answer = await ask('/api/stand_in', { page: panel.page, target: target.name, every_ms });
  if (answer.outcome === 'failed') {
    if (every_ms && !before) panel.standing.delete(target.name);
    show(feedback, 'failed', inWords(answer));
    return;
  }
  if (!every_ms) panel.standing.delete(target.name);
  logged(`${target.name} ← toggle by itself`, 'note', every_ms ? `every ${every_ms} ms, until stopped or this page closes` : 'stopped');
  touched(`standing:${target.name}`), touched('standing');
}

function standIn(scoped, target, feedback) {
  const every = el('input', { class: 'num narrow', type: 'number', min: 10, step: 10, value: TOGGLE_EVERY_MS, 'aria-label': `Toggle ${target.name} every so many milliseconds` });
  const beat = el('span', { class: 'beat' });
  const text = el('span');
  const start = el('button', { class: 'btn small', type: 'button', text: 'Start' });
  const row = el('div', { class: 'standing', hidden: true }, beat, text, every, el('span', { text: 'ms' }), start);
  const opener = el('button', {
    class: 'btn quiet small', type: 'button', text: '⟳', 'aria-expanded': 'false',
    title: 'Let this level toggle by itself at an interval, in place of a client the machine expects (a heartbeat, for one). It stops when this page closes.',
    'aria-label': `Let ${target.name} toggle by itself`,
    onclick: () => { row.hidden = !row.hidden; opener.setAttribute('aria-expanded', String(!row.hidden)); },
  });
  const key = `standing:${target.name}`;
  scoped.watch([key], () => {
    const on = panel.standing.get(target.name);
    row.dataset.on = Boolean(on);
    if (on) row.hidden = false;
    beat.hidden = !on;
    every.hidden = Boolean(on);
    every.nextElementSibling.hidden = Boolean(on);
    start.textContent = on ? 'Stop' : 'Start';
    text.textContent = !on ? 'toggle every' : on.applied === false
      ? `toggling every ${on.every_ms} ms, but its commands are rejected`
      : `toggling by itself every ${on.every_ms} ms`;
  });
  start.addEventListener('click', () => {
    setToggling(target, panel.standing.has(target.name) ? 0 : Math.max(10, Number(every.value) || TOGGLE_EVERY_MS), feedback);
  });
  start.disabled = !panel.description.may_command;
  return { opener, row };
}

// ---- targets the person pinned: in view above every view ----

function setPinned(name, on) {
  panel.pinned = on ? [...panel.pinned, name] : panel.pinned.filter((one) => one !== name);
  keep('pinned', panel.pinned);
  touched('pinned');
}

function pin(scoped, target) {
  const made = el('button', { class: 'pin', type: 'button', onclick: () => setPinned(target.name, !panel.pinned.includes(target.name)) });
  scoped.watch(['pinned'], () => {
    const on = panel.pinned.includes(target.name);
    made.textContent = on ? '★' : '☆';
    made.setAttribute('aria-pressed', String(on));
    made.title = on ? 'Unpin' : 'Pin: keep it in view above every view';
    made.setAttribute('aria-label', `${on ? 'Unpin' : 'Pin'} ${target.name}`);
  });
  return made;
}

/** A pinned target above the views: what it reads, a written level's switch and its toggling. Its name shows its widget beside the view. */
function pinnedItem(scoped, target) {
  const feedback = el('span', { class: 'fb', role: 'status' });
  const isLevel = target.kind === 'boolean';
  const written = isWrittenLevel(target);
  const name = el('button', { class: 'pinned-name', type: 'button', text: target.name, title: 'Show it beside the view', onclick: () => inspect(target.name) });
  const toggling = written && el('button', {
    class: 'btn quiet small', type: 'button', text: '⟳', disabled: !panel.description.may_command,
    onclick: () => setToggling(target, panel.standing.has(target.name) ? 0 : TOGGLE_EVERY_MS, feedback),
  });
  if (toggling) scoped.watch([`standing:${target.name}`], () => {
    const on = panel.standing.get(target.name);
    toggling.setAttribute('aria-pressed', String(Boolean(on)));
    toggling.dataset.rejected = on?.applied === false;
    toggling.title = !on ? `Let it toggle by itself every ${TOGGLE_EVERY_MS} ms, until stopped or this page closes`
      : `Toggles by itself every ${on.every_ms} ms${on.applied === false ? ', but its commands are rejected' : ''}: stop it`;
    toggling.setAttribute('aria-label', `${on ? 'Stop toggling' : 'Toggle'} ${target.name} by itself`);
  });
  return el('span', { class: 'pinned-item' },
    written ? levelSwitch(scoped, target, feedback) : isLevel ? lamp(scoped, target) : '', name, toggling,
    isLevel ? '' : liveValue(scoped, target), pin(scoped, target), feedback);
}

// ---- one widget per kind of target ----

/** What is shown under a whole: a line for each plain part, its conditions as chips, and each
 *  part that has a widget of its own folded shut. `shown` are the parts the whole shows itself. */
function partsOf(scoped, target, shown = []) {
  const rest = target.parts.filter((one) => !shown.includes(one));
  if (!rest.length) return null;
  const folded = rest.filter(isFolded);
  const conditions = rest.filter((one) => !isFolded(one) && isCondition(one));
  const others = rest.filter((one) => !isFolded(one) && !isCondition(one));
  const rows = others.map((one) => partRow(scoped, one));
  const chips = conditions.length ? el('div', { class: 'axis-conditions' }, conditions.map((one) => conditionChip(scoped, one))) : null;
  return el('div', { class: 'w-parts' }, rows, chips, folded.map((one) => fold(scoped, one)));
}

/** A part with its own widget, shut until opened. Its line says what it reads and whether anything under it is raised. */
function fold(scoped, part) {
  const inside = [part, ...below(part)];
  const up = el('span', { class: 'fold-raised' });
  const isLevel = part.kind === 'boolean';
  const made = el('details', { class: 'fold', 'data-fold': part.name },
    el('summary', {}, isLevel ? lamp(scoped, part) : '', el('span', { class: 'w-name', text: part.name }),
      el('span', { class: 'hint', text: words(part.kind) }), el('span', { class: 'w-spacer' }), up, isLevel ? '' : liveValue(scoped, part)),
    widget(scoped, part));
  made.dataset.search = inside.map((one) => one.name).join(' ').toLowerCase();
  const conditions = inside.filter(isCondition);
  scoped.watch(conditions.map((one) => one.name), () => {
    const now = conditions.filter(raised);
    say(up, `${now.length} raised`);
    mark(made, 'raised', now.length > 0);
  });
  return made;
}

function partRow(scoped, target) {
  const feedback = el('div', { class: 'fb', role: 'status' });
  const under = [];
  return el('div', {}, el('div', { class: 'part' }, controlFor(scoped, target, feedback, under)), under, feedback);
}

function conditionChip(scoped, target) {
  const chip = el('span', { class: 'chip', text: nameUnder(target) ?? target.name, title: `${target.name}: a condition its device reports` });
  scoped.watch([target.name], () => mark(chip, 'raised', raised(target)));
  return chip;
}

/** The line of one target: what it reads, and what can be given to it. What belongs under the
 *  line is put in `under`. */
/** A written level's switch. `data-switches` names the level for what switches it from elsewhere on the page. */
function levelSwitch(scoped, target, feedback) {
  const flip = el('button', { class: 'switch', type: 'button', role: 'switch', disabled: !panel.description.may_command, 'aria-label': `Switch ${target.name}`, 'data-switches': target.name });
  scoped.watch([target.name], () => flip.setAttribute('aria-checked', known(target.name) ? String(levelOf(target.name)) : 'mixed'));
  flip.addEventListener('click', () => {
    const to = !levelOf(target.name);
    give([{ target: target.name, value: { boolean: to } }], feedback, `${target.name} ← ${to ? 'on' : 'off'}`);
  });
  return flip;
}

function controlFor(scoped, target, feedback, under = []) {
  const name = [shortName(target), pin(scoped, target)];
  const spacer = el('span', { class: 'w-spacer' });
  const may = panel.description.may_command;
  if (isReadLevel(target)) {
    return [lamp(scoped, target), name, spacer, liveValue(scoped, target)];
  }
  if (isWrittenLevel(target)) {
    const standing = standIn(scoped, target, feedback);
    under.push(standing.row);
    return [levelSwitch(scoped, target, feedback), name, spacer, standing.opener, liveValue(scoped, target)];
  }
  if (takesANumber(target)) {
    const limits = target.limits.value;
    const field = numberField(limits, `A value for ${target.name}`, target.kind);
    const set = el('button', { class: 'btn small', type: 'button', text: 'Set', disabled: !may });
    giving(field, set, feedback, (number) => give([{ target: target.name, value: givenAs(target, number) }], feedback, `${target.name} ← ${typed(number)}`));
    field.placeholder = 'a new value';
    const range = limitsHint(limits);
    under.push(el('div', { class: 'w-sub' }, field, set, range && el('span', { class: 'hint', text: `within ${range}${target.unit ? ` ${target.unit}` : ''}` })));
    return [name, spacer, liveValue(scoped, target)];
  }
  if (isState(target)) {
    const state = el('span', { class: 'state' });
    scoped.watch([target.name], () => {
      const word = valueText(target)?.[0] ?? (freshness(target.name) === 'never' ? 'never read' : '—');
      say(state, word);
      mark(state, 'state', word);
    });
    return [name, spacer, state];
  }
  return [name, spacer, liveValue(scoped, target)];
}

function plainWidget(scoped, target) {
  const feedback = el('div', { class: 'fb', role: 'status' });
  const root = el('div', { class: `w w-${target.kind}` });
  const under = [];
  const main = el('div', { class: 'w-main' }, controlFor(scoped, target, feedback, under));
  main.append(staleTag(scoped, [target.name], root));
  root.append(main, ...under, feedback, partsOf(scoped, target) ?? '');
  return root;
}

function readout(scoped, label, target) {
  return el('span', { class: 'readout' }, el('span', { class: 'label', text: label }), liveValue(scoped, target), pin(scoped, target));
}

function axisWidget(scoped, axis) {
  const names = panel.description.names.axis_part;
  const the = (key) => panel.targets.get(part(axis, key));
  const taken = Object.keys(names).map(the).filter(Boolean);
  const may = panel.description.may_command;
  const feedback = el('div', { class: 'fb', role: 'status' });
  const root = el('div', { class: 'w w-axis' });
  const state = el('span', { class: 'state' });
  const command = (text, value, klass = '') => {
    const button = el('button', { class: `btn ${klass}`, type: 'button', text, disabled: !may });
    button.addEventListener('click', () => give([{ target: axis.name, value: { axis_command: value } }], feedback, `${axis.name} ← ${words(typeof value === 'string' ? value : Object.keys(value)[0])}${typeof value === 'string' ? '' : ' ' + whole(Object.values(Object.values(value)[0])[0] ?? Object.values(value)[0])}`));
    return button;
  };
  const buttons = {
    enable: command('Enable', 'enable'), disable: command('Disable', 'disable'), home: command('Home', 'home'),
    reset_fault: command('Reset fault', 'reset_fault'),
    ...(axis.features.includes('hold') && { hold: command('Hold', 'hold'), resume: command('Resume', 'resume') }),
    stop: command('STOP', 'stop', 'stop'),
  };
  // In which states a command has something to do. The others stay usable: the machine decides.
  const likely = {
    enable: ['disabled'], disable: ['not_homed', 'idle', 'homing', 'moving', 'error'], home: ['not_homed', 'idle'],
    reset_fault: [], hold: ['moving'], stop: ['moving', 'homing'],
  };
  // An axis in error without a fault of its drive gave up a command: a homing ends that, not a reset.
  const driveFault = panel.targets.get(`${axis.name}.${panel.description.names.axis_condition.drive_fault}`);
  const endsError = () => (driveFault && levelOf(driveFault.name) === false ? 'home' : 'reset_fault');
  const gaveUp = el('p', { class: 'muted', hidden: true, text: 'Its drive reports no fault and did not take the last command. Home it to go on.' });
  const position = the('position');
  const travel = axis.limits.position;
  const hasTravel = travel && travel.min !== null && travel.max !== null && travel.max > travel.min;
  const at = el('div', { class: 'travel-at' });
  const fill = el('div', { class: 'travel-fill' });
  const end = el('div', { class: 'travel-end', hidden: true, title: 'Where its move ends' });
  const along = (value) => `${Math.min(100, Math.max(0, ((value - travel.min) / (travel.max - travel.min)) * 100))}%`;
  const moves = axis.features.includes('positioning');
  // An end of the travel, as the limit the machine states: where the axis can be moved, a press moves it there.
  const toEnd = (limit, called) => (moves && may
    ? el('button', { class: 'btn quiet small', type: 'button', text: limit === 'min' ? `⇤ ${measured(travel.min)}` : `${measured(travel.max)} ⇥`, title: `Move to the ${called} of its travel`, onclick: () => moveTo(axis, travel[limit], feedback) })
    : el('span', { text: measured(travel[limit]) }));
  const track = el('div', { class: 'travel-bar', role: 'img', 'aria-label': `Where ${axis.name} is in its travel` }, fill, at, end);
  const bar = hasTravel && position ? el('div', { class: 'travel' }, track,
    el('div', { class: 'travel-scale' }, toEnd('min', 'start'), el('span', { text: `travel, ${axis.unit ?? 'in the drive\'s units'}` }), toEnd('max', 'end'))) : null;

  const watched = [axis.name, ...taken.map((one) => one.name), ...(driveFault ? [driveFault.name] : [])];
  scoped.watch(watched, () => {
    const now = known(axis.name) ? valueOf(axis.name).axis : null;
    const held = the('held') && levelOf(the('held').name) === true;
    say(state, (now ? words(now) : freshness(axis.name) === 'never' ? 'never read' : '—') + (held ? ', held' : ''));
    mark(state, 'state', now ?? 'unknown');
    for (const [key, button] of Object.entries(buttons)) {
      const fits = key === 'resume' ? held : !now || likely[key].includes(now) || (now === 'error' && key === endsError());
      button.classList.toggle('unlikely', !fits && key !== 'stop');
      const why = fits ? '' : `The axis is ${words(now)}: this will probably be refused. The machine decides.`;
      if (button.title !== why) button.title = why;
    }
    gaveUp.hidden = !(now === 'error' && endsError() === 'home');
    if (bar) {
      const where = known(position.name) ? numberOf(position.name) : null;
      at.hidden = where === null;
      fill.hidden = where === null;
      if (where !== null) { at.style.left = along(where); fill.style.width = along(where); }
      const moveEnd = the('move_end');
      const to = moveEnd && known(moveEnd.name) ? numberOf(moveEnd.name) : null;
      end.hidden = to === null;
      if (to !== null) end.style.left = along(to);
    }
  });

  const head = el('div', { class: 'axis-head' }, el('span', { class: 'w-name', text: axis.name }), pin(scoped, axis), state, staleTag(scoped, watched, root),
    el('div', { class: 'axis-read' },
      position && readout(scoped, 'position', position), the('speed') && readout(scoped, 'speed', the('speed')),
      the('torque') && readout(scoped, 'torque', the('torque'))));

  const to = numberField(travel, `A position for ${axis.name}`);
  to.placeholder = limitsHint(travel) ?? 'position';
  const go = el('button', { class: 'btn primary', type: 'button', text: 'Move to', disabled: !may });
  giving(to, go, feedback, (number) => moveTo(axis, number, feedback));
  const span = hasTravel ? travel.max - travel.min : 1000;
  if (bar && moves && may) {
    track.title = 'Click or drag: move it there';
    pointsTo(track, axis, 0, () => ({
      place(event) {
        const box = track.getBoundingClientRect();
        return neat(travel.min + ((event.clientX - box.left) / box.width) * span, span / box.width, travel);
      },
      feedback: () => feedback,
    }));
  }
  const step = el('input', { class: 'num narrow', type: 'number', min: 0, step: 'any', value: Number((10 ** Math.floor(Math.log10(span / 20))).toPrecision(12)), 'aria-label': `The size of a step of ${axis.name}` });
  // A step is a move to a position the page works out, since an axis need not take a move by
  // a distance: that far from where the axis's move ends, or from where the axis stands where
  // it has no such end.
  const measuredNow = (target) => (target && known(target.name) ? numberOf(target.name) : null);
  const by = (sign) => el('button', {
    class: 'btn', type: 'button', text: sign > 0 ? '+ step' : '− step', disabled: !may,
    onclick: () => {
      const distance = sign * Math.abs(Number(step.value));
      const from = measuredNow(the('move_end')) ?? measuredNow(position);
      if (!distance) show(feedback, 'not_given', '✗ not sent: type the size of a step first');
      else if (from === null) show(feedback, 'failed', '✗ where the axis is is not known');
      else moveTo(axis, from + distance, feedback);
    },
  });
  const setting = (key, label) => {
    const target = the(key);
    if (!target) return null;
    const field = numberField(target.limits.value, `${label} of ${axis.name}`, target.kind);
    field.classList.add('narrow');
    field.placeholder = 'new';
    field.title = limitsHint(target.limits.value) ? `within ${limitsHint(target.limits.value)}` : '';
    const set = el('button', { class: 'btn small', type: 'button', text: 'Set', disabled: !may });
    giving(field, set, feedback, (number) => give([{ target: target.name, value: givenAs(target, number) }], feedback, `${target.name} ← ${typed(number)}`));
    return el('div', { class: 'row setting' }, el('label', { text: label }), liveValue(scoped, target), field, set);
  };
  const following = (key, label, limits) => {
    const field = numberField(null, `${label} for ${axis.name} to follow`);
    field.placeholder = limits?.max ? `± ${measured(limits.max)}` : label;
    const follow = el('button', { class: 'btn small', type: 'button', text: `Follow ${label}`, disabled: !may });
    giving(field, follow, feedback, (number) => give([{ target: axis.name, value: { axis_command: { [key]: number } } }], feedback, `${axis.name} ← follow ${label} ${measured(number)}`));
    return el('div', { class: 'row' }, field, follow);
  };

  const code = the('fault_code');
  const faultText = el('span', { class: 'fault-text' });
  if (code) scoped.watch([code.name], () => {
    const number = known(code.name) ? numberOf(code.name) : 0;
    const meaning = meaningOf(code);
    faultText.textContent = number ? `fault 0x${number.toString(16).toUpperCase()}${meaning ? `: ${meaning}` : ''}` : '';
    faultText.title = number ? `${code.name} reads ${number}` : '';
  });
  // A level the axis reports that is no condition: its lamp says it under the part's own name;
  // words are added only where it is not known.
  const flags = axis.parts.filter((one) => isReadLevel(one) && !isFolded(one) && !isCondition(one));
  const flag = (target) => {
    const unknown = el('span', { class: 'hint' });
    scoped.watch([target.name], () => { unknown.textContent = known(target.name) ? '' : freshness(target.name) === 'never' ? '(the drive does not tell)' : '(not known yet)'; });
    const label = words(target.name.slice(axis.name.length + 1));
    return el('span', { class: 'flag' }, lamp(scoped, target), el('span', { class: 'label', text: label }), unknown);
  };

  const body = el('div', { class: 'axis-body' },
    el('div', { class: 'axis-block' }, el('h3', { text: 'Commands' }),
      el('div', { class: 'row' }, buttons.enable, buttons.disable, buttons.home, buttons.reset_fault),
      el('div', { class: 'row' }, buttons.stop, buttons.hold, buttons.resume)),
    moves && el('div', { class: 'axis-block' }, el('h3', { text: 'Move' }),
      el('div', { class: 'row' }, to, go),
      el('div', { class: 'row' }, by(-1), by(1), el('label', { text: 'of' }), step, el('span', { class: 'hint', text: axis.unit ?? '' }))),
    (the('move_speed') || the('move_acceleration')) && el('div', { class: 'axis-block' }, el('h3', { text: 'Its moves are made at' }),
      setting('move_speed', 'speed'), setting('move_acceleration', 'acceleration')),
    (axis.features.includes('speed') || axis.features.includes('torque')) && el('div', { class: 'axis-block' }, el('h3', { text: 'Follow, until a stop' }),
      axis.features.includes('speed') && following('speed', 'speed', axis.limits.speed),
      axis.features.includes('torque') && following('torque', 'torque', axis.limits.torque)));
  const conditions = axis.parts.filter((one) => !isFolded(one) && isCondition(one));
  const reports = el('div', { class: 'axis-reports' }, ...flags.map(flag),
    el('span', { class: 'axis-conditions' }, conditions.map((one) => conditionChip(scoped, one))), faultText);

  root.append(head, bar ?? '', reports, gaveUp, feedback, body, partsOf(scoped, axis, [...taken, ...flags, ...conditions]) ?? '');
  return root;
}

function widget(scoped, target) {
  const made = target.kind === 'axis' ? axisWidget(scoped, target) : plainWidget(scoped, target);
  made.dataset.target = target.name;
  return made;
}

// ---- the list of targets, in groups ----

/** The function block a target is a signal of, by its name; null for any other target. */
function blockOf(target) {
  const block = target.name.split('.')[0];
  const named = target.name.includes('.') && panel.description.function_blocks.includes(block);
  return named && target.device === null && target.kind !== 'axis' ? block : null;
}

const signalsOf = (block) => [...panel.targets.values()].filter((one) => !one.whole && blockOf(one) === block);

function groupOf(target) {
  const description = panel.description;
  const hasAxis = target.kind === 'axis';
  const ofTheCycle = target.name.startsWith(description.names.bus.prefix);
  if (target.display_group) return { key: `group:${target.display_group}`, title: target.display_group, order: hasAxis ? 0 : ofTheCycle ? 5 : 1 };
  if (target.device !== null) {
    const device = description.devices[target.device];
    return { key: `device:${target.device}`, title: device?.name ?? 'Device', sub: `ring position ${target.device}`, order: hasAxis ? 0 : 2, at: target.device };
  }
  if (hasAxis) return { key: 'axes', title: 'Axes', sub: 'on no single device', order: 0, at: -1 };
  const block = blockOf(target);
  if (block) return { key: `block:${block}`, title: block, sub: 'function block', order: 3 };
  return { key: 'virtual', title: 'Virtual signals', sub: 'held by the machine\'s server, backed by no terminal', order: 4 };
}

function buildTargets() {
  const view = byId('view-targets');
  view.replaceChildren();
  const groups = new Map();
  for (const target of panel.targets.values()) {
    if (target.whole) continue;
    const group = groupOf(target);
    if (!groups.has(group.key)) groups.set(group.key, { ...group, targets: [] });
    const into = groups.get(group.key);
    into.order = Math.min(into.order, group.order);
    into.targets.push(target);
  }
  const ordered = [...groups.values()].sort((a, b) => a.order - b.order || (a.at ?? 0) - (b.at ?? 0));
  for (const group of ordered) {
    const body = el('div', { class: 'group-body' }, group.targets.map((target) => {
      const made = widget(scopes.targets, target);
      made.dataset.count = 1 + below(target).length;
      made.dataset.search = [target.name, ...below(target).map((one) => one.name), group.title, group.sub ?? '', words(target.kind)].join(' ').toLowerCase();
      return made;
    }));
    const count = el('span', { class: 'group-count' });
    const summary = el('summary', {}, el('span', { class: 'group-title', text: group.title }), group.sub && el('span', { class: 'group-sub', text: group.sub }), count);
    const made = el('details', { class: 'group', open: !panel.shutGroups.has(group.key) }, summary, body);
    // After the click has opened or shut it: that is how the person wants this group, here and at the next visit.
    summary.addEventListener('click', () => setTimeout(() => {
      delete made.dataset.openedFor;
      if (made.open) panel.shutGroups.delete(group.key); else panel.shutGroups.add(group.key);
      keep('shut-groups', [...panel.shutGroups]);
    }));
    view.append(made);
  }
  view.append(el('p', { class: 'empty', id: 'nothing-shown', hidden: true, text: 'Nothing matches. Esc clears the filter.' }));
  applyFilter();
}

function isActive(target) {
  const all = [target, ...below(target)];
  const now = Date.now();
  if (all.some((one) => raised(one) || panel.standing.has(one.name))) return true;
  if (all.some((one) => now - (reading(one.name)?.changedAt ?? 0) < 6000)) return true;
  return all.some((one) => ['moving', 'homing', 'error'].includes(valueOf(one.name)?.axis));
}

function applyFilter() {
  const terms = panel.filter.toLowerCase().split(/\s+/).filter(Boolean);
  const narrowed = terms.length > 0 || panel.activeOnly;
  let any = false;
  for (const group of document.querySelectorAll('#view-targets .group')) {
    // Counted in targets, parts included.
    let visible = 0;
    let total = 0;
    for (const made of group.querySelectorAll(':scope > .group-body > .w')) {
      const target = panel.targets.get(made.dataset.target);
      const matches = terms.every((term) => made.dataset.search.includes(term)) && (!panel.activeOnly || isActive(target));
      made.hidden = !matches;
      total += Number(made.dataset.count);
      if (matches) visible += Number(made.dataset.count);
      for (const folded of made.querySelectorAll('details.fold')) {
        const holds = terms.length > 0 && terms.every((term) => folded.dataset.search.includes(term));
        if (holds && !folded.open) {
          folded.open = true;
          folded.dataset.openedFor = 'filter';
        } else if (!holds && folded.dataset.openedFor) {
          folded.open = false;
          delete folded.dataset.openedFor;
        }
      }
    }
    group.hidden = visible === 0;
    any ||= visible > 0;
    // What the list is narrowed to is shown, also in a group the person shut.
    if (narrowed && !group.open) {
      group.open = true;
      group.dataset.openedFor = 'filter';
    } else if (!narrowed && group.dataset.openedFor) {
      group.open = false;
      delete group.dataset.openedFor;
    }
    group.querySelector('.group-count').textContent = visible === total ? `${total}` : `${visible} of ${total}`;
  }
  const nothing = byId('nothing-shown');
  if (nothing) {
    nothing.hidden = any;
    nothing.textContent = panel.activeOnly && !terms.length ? 'Nothing is raised, moving or changing right now.' : 'Nothing matches. Esc clears the filter.';
  }
}

/** Brings a target into view in the list, whatever was hiding it. */
function reveal(name) {
  const target = panel.targets.get(name);
  if (!target) return;
  selectView('targets');
  const at = (one) => document.querySelector(`#view-targets .w[data-target="${CSS.escape(one.name)}"]`);
  if (at(topOf(target))?.hidden) {
    panel.filter = '';
    byId('filter').value = '';
    setActiveOnly(false);
    applyFilter();
  }
  const made = at(widgetOwner(target));
  if (!made) return;
  for (let around = made.closest('details'); around; around = around.parentElement.closest('details')) around.open = true;
  made.scrollIntoView({ block: 'center', behavior: 'smooth' });
  made.dataset.flash = 'true';
  setTimeout(() => delete made.dataset.flash, 1800);
}

// ---- what is always in view ----

function buildTop() {
  const description = panel.description;
  byId('machine-name').textContent = description.machine;
  document.title = `${description.simulated ? 'simulated · ' : ''}${description.machine} · debug panel`;
  byId('simulated').hidden = !description.simulated;
  const may = byId('may-command');
  may.hidden = false;
  may.dataset.state = description.may_command ? 'yes' : 'no';
  may.textContent = description.may_command ? 'may command' : 'read only';
  may.title = description.may_command
    ? `This panel speaks version ${description.panel_version} of the interface, as the server does.`
    : `This panel speaks version ${description.panel_version} of the interface and the server ${description.interface_version}: it may read and may not command.`;

  const bus = byId('bus');
  bus.replaceChildren();
  const names = description.names.bus;
  const controlLoss = panel.targets.get(names.control_loss);
  if (controlLoss) {
    const text = el('b', { class: 'plain' });
    const light = el('span', { class: 'lamp', role: 'img' });
    const made = el('span', { class: 'stat', title: controlLoss.name }, light, text);
    scopes.top.watch([controlLoss.name], () => {
      const cause = valueText(controlLoss)?.[0];
      const lost = cause !== undefined && numberOf(controlLoss.name) !== 0;
      text.textContent = cause === undefined ? 'control —' : lost ? `no control: ${cause}` : 'in control';
      light.dataset.level = cause === undefined ? 'unknown' : lost ? 'raised' : 'on';
      made.dataset.level = lost ? 'fault' : '';
    });
    bus.append(made);
  }
  bus.append(el('span', { class: 'stat', title: 'The period of the cycle' }, el('span', { text: 'cycle' }), el('b', { text: `${whole(description.period_us)} us` })));
  // Whatever else the machine tells about its ring and cycle, by kind and unit: a level that is
  // on, a count that is not zero and a time over half the cycle's period are marked. Of the
  // cycle's times only the longest a period took is here, beside the period; the list has all.
  for (const target of panel.targets.values()) {
    if (!target.name.startsWith(names.prefix) || target === controlLoss || target.whole) continue;
    if (target.unit === 'us' && target.name !== names.cycle_longest) continue;
    const label = el('span', { text: words(target.name.slice(names.prefix.length)) });
    const isLevel = target.kind === 'boolean';
    const value = isLevel ? lamp(scopes.top, target) : el('b');
    const made = el('span', { class: 'stat', title: target.name }, isLevel ? [value, label] : [label, value]);
    scopes.top.watch([target.name], () => {
      if (isLevel) {
        made.dataset.level = levelOf(target.name) ? 'attention' : '';
        return;
      }
      const text = known(target.name) ? valueText(target) : null;
      sayReading(value, text ? [text[0], text[1]].filter(Boolean).join(' ') : '—');
      const number = numberOf(target.name) ?? 0;
      const marked = target.unit === 'us' ? number > description.period_us / 2 : !target.unit && number !== 0;
      made.dataset.level = text && marked ? 'attention' : '';
    });
    bus.append(made);
  }

  const notices = byId('notices');
  notices.replaceChildren();
  if (description.ring_mismatches.length) {
    notices.append(el('div', { class: 'notice', 'data-level': 'fault' }, el('b', { text: 'The ring does not match the machine\'s configuration, so every command is rejected. ' }), description.ring_mismatches.join('; ')));
  }
  if (!description.may_command) notices.append(el('div', { class: 'notice' }, el('b', { text: 'Read only. ' }), may.title));

  const pinned = byId('pinned');
  scopes.top.watch(['pinned'], () => {
    pinnedScope.drop();
    pinned.hidden = panel.pinned.length === 0;
    pinned.replaceChildren(...panel.pinned.map((name) => pinnedItem(pinnedScope, panel.targets.get(name))));
  });

  // A pinned level says at its pin that it toggles.
  const toggling = byId('standing');
  scopes.top.watch(['standing', 'pinned'], () => {
    const elsewhere = [...panel.standing].filter(([name]) => !panel.pinned.includes(name));
    toggling.hidden = elsewhere.length === 0;
    toggling.replaceChildren(el('span', { class: 'beat' }), el('span', { text: 'toggling by itself:' }),
      ...elsewhere.map(([name, on]) => el('button', {
        class: 'chip', type: 'button', text: `${name} every ${on.every_ms} ms`, title: 'Show it in the list',
        'data-rejected': on.applied === false, onclick: () => reveal(name),
      })));
  });

  const collected = byId('collected');
  byId('collect').disabled = !description.may_command;
  scopes.top.watch(['collected'], () => {
    const group = panel.collected;
    byId('collect').setAttribute('aria-pressed', String(group !== null));
    collected.hidden = group === null;
    if (!group) return;
    collected.replaceChildren(
      el('span', { text: group.length ? 'To be given together, in this order:' : 'Collecting: what you command now is not given yet. A stop is given at once.' }),
      ...group.map((one) => el('button', { class: 'chip', type: 'button', text: `${one.what} ✕`, title: 'Take it out of the group', onclick: () => takeOut(one) })),
      group.length ? el('button', { class: 'btn primary small', type: 'button', text: `Give ${group.length} together`, onclick: giveCollected }) : '',
      el('button', { class: 'btn quiet small', type: 'button', text: 'Drop', title: 'Give nothing of it, and give each command at once again', onclick: () => collect(false) }));
  });

  const strip = byId('raised');
  const conditions = [...panel.targets.values()].filter(isCondition);
  scopes.top.watch(conditions.map((one) => one.name), () => {
    const up = conditions.filter(raised);
    strip.dataset.none = up.length === 0;
    strip.replaceChildren(el('span', { class: 'raised-title', text: `${up.length || 'nothing'} raised` }),
      ...up.map((one) => el('button', { class: 'chip', type: 'button', 'data-raised': 'true', text: one.name, title: 'Show it in the list', onclick: () => reveal(one.name) })));
    if (panel.activeOnly) applyFilter();
  });
}

function setLink(state, text) {
  const away = state === 'away';
  if (panel.away !== away) {
    panel.away = away;
    for (const name of panel.targets.keys()) touched(name);
  }
  document.body.dataset.link = state;
  byId('link').dataset.state = state;
  byId('link-text').textContent = text;
}

// A view's title and the count beside it, by the name the panel program gives the view.
const VIEWS = {
  schematic: ['Schematic', () => ''],
  targets: ['Targets', () => panel.targets.size],
  ring: ['Ring', () => panel.description.devices.length],
  objects: ['Objects', () => ''],
};
/** The machine's views in the order the panel program gives them; the page opens on the first. */
const shownViews = () => (panel.description?.views ?? []).filter((key) => VIEWS[key]);

function buildViews() {
  const nav = byId('views');
  nav.replaceChildren(...shownViews().map((key, at) => {
    const [title, count] = VIEWS[key];
    return el('button', { type: 'button', role: 'tab', 'data-view': key, title: `${title} (${at + 1})`, onclick: () => selectView(key) }, title, el('span', { class: 'count', text: count() }));
  }));
  showView(shownViews().includes(panel.view) ? panel.view : shownViews()[0]);
}

/** Gives the drawing the whole window and nothing else, or takes it back. While it has the
 *  window a pick shows nothing beside it: an output is still switched by its click, and what
 *  was not carried out is said in a note over the drawing. */
function fullDrawing(on) {
  if (on) document.body.dataset.full = 'schematic';
  else delete document.body.dataset.full;
  beside([]);
  for (const button of document.querySelectorAll('.schematic-full')) {
    button.setAttribute('aria-pressed', String(on));
    button.title = on ? FULL_LEAVE : FULL_TAKE;
    button.setAttribute('aria-label', button.title);
  }
}
const FULL_TAKE = 'Give the drawing the whole window';
const FULL_LEAVE = 'Back to the page (Esc)';
/** Four corners pointing outwards. */
const FULL_ICON = '<svg viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 6V2h4M10 2h4v4M14 10v4h-4M6 14H2v-4"/></svg>';

function showView(view) {
  if (view !== 'schematic' && document.body.dataset.full) fullDrawing(false);
  panel.view = view;
  for (const key of Object.keys(VIEWS)) byId(`view-${key}`).hidden = key !== view;
  for (const tab of byId('views').children) tab.setAttribute('aria-selected', String(tab.dataset.view === view));
  catchUp();
}

/** Shows the view the person picked and keeps it in the address, so a reload or a link opens it. */
function selectView(view) {
  showView(view);
  const address = new URL(location.href);
  address.searchParams.set('view', view);
  history.replaceState(null, '', address);
}

// ---- what the person picked, beside the view ----

const everywhere = (selector) => [...document.querySelectorAll(selector), ...(panel.drawn?.querySelectorAll(selector) ?? [])];

/** Shows the widgets of these targets beside the view, under a title; without any, nothing is beside it. */
function beside(owners, title) {
  panel.inspectorScope?.drop();
  const aside = byId('inspector');
  everywhere('[data-selected="true"]').forEach((one) => delete one.dataset.selected);
  panel.inspected = owners[0]?.name ?? null;
  aside.hidden = owners.length === 0;
  if (!owners.length) return;
  panel.inspectorScope = scope();
  const close = el('button', { class: 'btn quiet small', type: 'button', text: '✕', 'aria-label': 'Close', onclick: () => beside([]) });
  const inList = el('button', { class: 'btn quiet small', type: 'button', text: 'show in the list', onclick: () => reveal(owners[0].name) });
  aside.replaceChildren(el('div', { class: 'inspector-head' }, el('span', { text: title }), inList, close), ...owners.map((owner) => widget(panel.inspectorScope, owner)));
}

function inspect(name) {
  const target = panel.targets.get(name);
  const owner = target ? widgetOwner(target) : null;
  beside(owner ? [owner] : [], owner && groupOf(owner).title);
  if (owner) everywhere(`[data-shows="${CSS.escape(owner.name)}"], svg [data-target="${CSS.escape(name)}"]`).forEach((one) => { one.dataset.selected = 'true'; });
}

const inspectBlock = (block) => beside(signalsOf(block), block);

// ---- the ring, from the description alone ----

function buildRing() {
  const view = byId('view-ring');
  const description = panel.description;
  const head = el('div', { class: 'ring-head' }, el('span', { text: `${description.devices.length} devices, in the order the ring has them. A target is shown on the device that carries it.` }));
  const cards = description.devices.map((device) => {
    const carried = [...panel.targets.values()].filter((one) => one.device === device.position);
    // A part is shown by its whole, unless its whole is on another device or on none.
    const wholes = carried.filter((one) => one.whole?.device !== device.position);
    const conditions = carried.filter(isCondition);
    const up = el('button', { class: 'chip device-raised', type: 'button', 'data-raised': 'true', hidden: true });
    const card = el('div', { class: 'device' });
    scopes.ring.watch(conditions.map((one) => one.name), () => {
      const now = conditions.filter(raised);
      card.dataset.raised = now.length > 0;
      up.hidden = now.length === 0;
      up.textContent = `${now.length} raised`;
      up.title = now.map((one) => one.name).join('\n');
      up.onclick = () => inspect(now[0].name);
    });
    const rows = wholes.map((target) => {
      const row = el('button', { class: 'mini', type: 'button', 'data-shows': target.name, title: 'Show this target', onclick: () => inspect(target.name) });
      const isLevel = target.kind === 'boolean';
      row.append(isLevel ? lamp(scopes.ring, target) : '', el('span', { class: 'w-name', text: target.name }), el('span', { class: 'w-spacer' }), isLevel ? '' : liveValue(scopes.ring, target));
      staleTag(scopes.ring, [target.name], row);
      return row;
    });
    const identity = `vendor 0x${device.vendor.toString(16).toUpperCase()} · product 0x${device.product.toString(16).toUpperCase()} · revision 0x${device.revision.toString(16).toUpperCase()}`;
    card.append(
      el('div', { class: 'device-head' }, el('span', { class: 'device-pos', text: device.position, title: 'Its position in the ring' }), el('span', { class: 'device-name', text: device.name }), up),
      el('div', { class: 'device-id', text: identity }),
      el('div', { class: 'device-body' }, rows.length ? rows : el('span', { class: 'hint', text: 'carries no target of the machine' })));
    return card;
  });
  view.replaceChildren(head, el('div', { class: 'ring' }, cards));
}

// ---- the machine's own drawing ----

const SVG = 'http://www.w3.org/2000/svg';

/** What the page takes from a drawing: its shapes and text. Nothing that runs or fetches. */
function harmless(node) {
  for (const child of [...node.children]) {
    const name = child.localName.toLowerCase();
    if (['script', 'foreignobject', 'iframe', 'embed', 'object'].includes(name)) {
      child.remove();
      continue;
    }
    for (const attribute of [...child.attributes]) {
      if (attribute.name.toLowerCase().startsWith('on')) child.removeAttribute(attribute.name);
    }
    harmless(child);
  }
}

async function buildSchematic() {
  const view = byId('view-schematic');
  view.replaceChildren();
  panel.drawn = null;
  if (!shownViews().includes('schematic')) return;
  let text;
  try {
    text = await (await fetch('/api/schematic')).text();
  } catch {
    view.append(el('p', { class: 'empty', text: 'The drawing could not be fetched from the panel program.' }));
    return;
  }
  const parsed = new DOMParser().parseFromString(text, 'image/svg+xml');
  const drawn = parsed.documentElement;
  if (drawn.localName !== 'svg' || parsed.querySelector('parsererror')) {
    view.append(el('p', { class: 'empty', text: 'The drawing is not an SVG file this browser can read.' }));
    return;
  }
  harmless(drawn);
  const svg = document.importNode(drawn, true);
  // In a shadow root: the drawing's own styles and class names stay its own.
  const frame = el('div', { class: 'schematic-frame' });
  const inside = frame.attachShadow({ mode: 'open' });
  inside.append(el('link', { rel: 'stylesheet', href: 'schematic.css' }), svg);
  panel.drawn = inside;
  for (const shape of svg.querySelectorAll('[data-target]')) {
    const target = panel.targets.get(shape.dataset.target);
    if (target) bindShape(shape, target);
    else shape.dataset.lacking = 'true';
  }
  const lacks = panel.description.schematic_lacks;
  if (lacks.length) {
    view.append(el('div', { class: 'notice' }, el('b', { text: 'The drawing names targets this machine does not have: ' }), lacks.join(', ')));
  }
  const full = Boolean(document.body.dataset.full);
  const toFull = el('button', { class: 'schematic-full', type: 'button', 'aria-pressed': String(full), title: full ? FULL_LEAVE : FULL_TAKE, 'aria-label': full ? FULL_LEAVE : FULL_TAKE });
  toFull.innerHTML = FULL_ICON;
  toFull.addEventListener('click', () => fullDrawing(!document.body.dataset.full));
  view.append(toFull, frame);
  // The whole box around a named group takes the pointer, also between its shapes: a shape of
  // that box, which paints nothing, is laid under the group's own. The boxes are measured once
  // the drawing is on the screen; one that is not shown has no sizes.
  const onScreen = new ResizeObserver(() => {
    if (!frame.offsetWidth) return;
    onScreen.disconnect();
    for (const group of svg.querySelectorAll('g[data-target]:not([data-lacking])')) {
      const box = group.getBBox();
      const under = document.createElementNS(SVG, 'rect');
      for (const side of ['x', 'y', 'width', 'height']) under.setAttribute(side, box[side]);
      for (const [name, value] of [['fill', 'none'], ['stroke', 'none'], ['pointer-events', 'all']]) under.setAttribute(name, value);
      group.insertBefore(under, [...group.children].find((child) => child.localName !== 'title') ?? null);
    }
  });
  onScreen.observe(frame);
}

function bindShape(shape, target) {
  shape.setAttribute('tabindex', '0');
  shape.setAttribute('role', 'button');
  // A written level is switched by the click, at its switch beside the drawing, where what came of it is said.
  // While the drawing has the window that switch is made and not shown, and nothing else is picked.
  const pick = () => {
    if (document.body.dataset.full && !isWrittenLevel(target)) return;
    inspect(target.name);
    if (isWrittenLevel(target)) byId('inspector').querySelector(`[data-switches="${CSS.escape(target.name)}"]`)?.click();
  };
  // The innermost named shape takes the click: one drawn inside another's is not also a pick of that one.
  shape.addEventListener('click', (event) => (event.stopPropagation(), pick()));
  shape.addEventListener('keydown', (event) => (event.key === 'Enter' || event.key === ' ') && (event.preventDefault(), event.stopPropagation(), pick()));
  let title = [...shape.children].find((child) => child.localName === 'title');
  const isText = ['text', 'tspan'].includes(shape.localName);
  if (!title && !isText) {
    title = document.createElementNS(SVG, 'title');
    shape.prepend(title);
  }
  // What moves the shape: an axis's position over its travel, or a number over its limits.
  const mover = target.kind === 'axis' ? panel.targets.get(part(target, 'position')) : target;
  const range = target.kind === 'axis' ? target.limits.position : target.limits.value;
  const travel = (shape.dataset.travel ?? '').split(/[\s,]+/).filter(Boolean).map(Number);
  const moves = travel.length === 2 && travel.every(Number.isFinite) && mover && range && range.min !== null && range.max !== null && range.max > range.min;
  const base = shape.getAttribute('transform') ?? '';
  const where = () => (mover && known(mover.name) ? numberOf(mover.name) : null);
  const placedAt = (at) => {
    const along = Math.min(1, Math.max(0, (at - range.min) / (range.max - range.min)));
    return `translate(${along * travel[0]} ${along * travel[1]}) ${base}`.trim();
  };
  if (moves && target.kind === 'axis' && target.features.includes('positioning') && panel.description.may_command) {
    draggedAlong(shape, target, travel, range, where, placedAt);
  }
  scopes.schematic.watch([...new Set([target.name, mover?.name ?? target.name])], () => {
    const fresh = freshness(target.name);
    mark(shape, 'fresh', fresh === 'unseen' ? 'never' : fresh);
    const value = known(target.name) ? valueOf(target.name) : null;
    const text = valueText(target);
    const said = text ? `${text[0]}${text[1] ? ` ${text[1]}` : ''}` : fresh === 'never' ? 'never read' : '—';
    if (title) say(title, `${target.name}: ${said}`);
    if (target.kind === 'boolean') mark(shape, 'level', value === null ? 'unknown' : !value.boolean ? 'off' : isCondition(target) ? 'raised' : 'on');
    else if (target.kind === 'axis') mark(shape, 'state', value?.axis ?? 'unknown');
    else {
      if (isState(target)) mark(shape, 'state', (value && meaningOf(target)) ?? 'unknown');
      if (isText) say(shape, shape.dataset.unit === 'none' && text ? text[0] : said);
    }
    const place = moves && where() !== null ? placedAt(where()) : null;
    if (place !== null && shape.getAttribute('transform') !== place) shape.setAttribute('transform', place);
  });
}

/** An axis's shape is dragged along its travel in the drawing to move the axis there. A copy of
 *  the shape shows where to while the pointer is held; the shape itself stays where the axis is. */
function draggedAlong(shape, axis, travel, range, where, placedAt) {
  pointsTo(shape, axis, DRAG_FROM_PX, (down) => {
    const from = where();
    const toScreen = shape.parentNode.getScreenCTM?.();
    if (from === null || !toScreen) return null;
    const toDrawing = toScreen.inverse();
    const span = range.max - range.min;
    const pixels = Math.hypot(toScreen.a * travel[0] + toScreen.c * travel[1], toScreen.b * travel[0] + toScreen.d * travel[1]);
    let copy = null;
    return {
      place(event) {
        const [x, y] = [event.clientX - down.clientX, event.clientY - down.clientY];
        const moved = [toDrawing.a * x + toDrawing.c * y, toDrawing.b * x + toDrawing.d * y];
        const along = (moved[0] * travel[0] + moved[1] * travel[1]) / (travel[0] ** 2 + travel[1] ** 2);
        return neat(from + along * span, span / pixels, range);
      },
      show(to) {
        if (to === null) {
          copy?.remove();
          copy = null;
          return;
        }
        if (!copy) {
          copy = shape.cloneNode(true);
          copy.removeAttribute('tabindex');
          delete copy.dataset.selected;
          copy.dataset.aimed = 'true';
          shape.after(copy);
        }
        copy.setAttribute('transform', placedAt(to));
      },
      feedback() {
        inspect(axis.name);
        return byId('inspector').querySelector(`.w[data-target="${CSS.escape(axis.name)}"] > .fb`);
      },
    };
  });
}

// ---- objects of a device's dictionary ----

function buildObjects() {
  const view = byId('view-objects');
  view.replaceChildren();
  if (!panel.description.object_access) return;
  const may = panel.description.may_command;
  const device = el('select', { 'aria-label': 'Device' }, panel.description.devices.map((one) => el('option', { value: one.position, text: `${one.position} · ${one.name}` })));
  const hex = (label, width, value) => el('input', { class: 'num narrow', type: 'text', 'aria-label': label, value, pattern: `(0x)?[0-9a-fA-F]{1,${width}}`, spellcheck: 'false' });
  const index = hex('Index, hexadecimal', 4, '0x1018');
  const subindex = hex('Subindex, hexadecimal', 2, '0x01');
  const data = el('input', { class: 'num', type: 'text', 'aria-label': 'Bytes to write, hexadecimal, in the order the device takes them', placeholder: '01 00', spellcheck: 'false', style: 'width: 14rem; text-align: left' });
  const feedback = el('div', { class: 'fb', role: 'status' });
  const result = el('div', { class: 'object-result' });
  const which = () => ({ device: Number(device.value), index: parseInt(index.value, 16), subindex: parseInt(subindex.value, 16) });
  const named = (object) => `device ${object.device} 0x${object.index.toString(16).toUpperCase().padStart(4, '0')}:${object.subindex.toString(16).toUpperCase().padStart(2, '0')}`;
  const valid = () => {
    const both = [index, subindex].every((field) => field.checkValidity() && field.value !== '');
    if (!both) show(feedback, 'failed', '✗ not sent: give the index and the subindex in hexadecimal, such as 0x1018 and 0x01');
    return both;
  };
  const line = (key, value) => el('div', {}, el('span', { class: 'k', text: key }), value);
  const shown = (bytes) => {
    const view = new DataView(Uint8Array.from(bytes).buffer);
    const lines = [line('bytes', bytes.map((byte) => byte.toString(16).toUpperCase().padStart(2, '0')).join(' ') || '(none)')];
    if (bytes.length === 1) lines.push(line('number', `${view.getUint8(0)} unsigned, ${view.getInt8(0)} signed`));
    if (bytes.length === 2) lines.push(line('number', `${view.getUint16(0, true)} unsigned, ${view.getInt16(0, true)} signed`));
    if (bytes.length === 4) lines.push(line('number', `${view.getUint32(0, true)} unsigned, ${view.getInt32(0, true)} signed`));
    if (bytes.length > 4 && bytes.every((byte) => byte === 0 || (byte >= 32 && byte < 127))) lines.push(line('text', String.fromCharCode(...bytes.filter(Boolean))));
    result.replaceChildren(...lines);
  };
  const read = el('button', { class: 'btn primary', type: 'button', text: 'Read', onclick: async () => {
    if (!valid()) return;
    show(feedback, 'pending', 'asked, waiting for the device…');
    const answer = await ask('/api/object/read', which(), { within: OBJECT_ANSWERED_WITHIN_MS });
    show(feedback, answer.outcome, inWords(answer));
    logged(`read ${named(which())}`, answer.outcome, inWords(answer));
    if (answer.outcome === 'done') shown(answer.data); else result.replaceChildren();
  } });
  const write = el('button', { class: 'btn', type: 'button', text: 'Write', disabled: !may, onclick: async () => {
    const bytes = data.value.trim().split(/[\s,]+/).filter(Boolean).map((byte) => parseInt(byte, 16));
    if (!valid() || !bytes.length || bytes.some((byte) => !(byte >= 0 && byte <= 255))) {
      show(feedback, 'failed', '✗ give the bytes as hexadecimal pairs, such as 01 00');
      return;
    }
    show(feedback, 'pending', 'given, waiting for the device…');
    const answer = await ask('/api/object/write', { ...which(), data: bytes }, { within: OBJECT_ANSWERED_WITHIN_MS });
    show(feedback, answer.outcome, inWords(answer));
    logged(`write ${named(which())} ← ${data.value.trim()}`, answer.outcome, inWords(answer));
  } });
  view.append(el('div', { class: 'objects' },
    el('h2', { text: 'An object of a device\'s dictionary' }),
    el('p', { class: 'muted', text: 'Read or written outside the cycle, by the device\'s mailbox. The server offers this because it was started for debugging.' }),
    el('div', { class: 'row' }, el('label', { text: 'device' }), device, el('label', { text: 'index' }), index, el('label', { text: 'subindex' }), subindex, read),
    el('div', { class: 'row' }, el('label', { text: 'bytes' }), data, write, el('span', { class: 'hint', text: 'lowest byte first for a number' })),
    feedback, result));
}

// ---- the machine, from its description ----

function adopt(description) {
  const same = panel.description && panel.description.boot_id === description.boot_id;
  panel.description = description;
  if (same) return;
  Object.values(scopes).forEach((one) => one.drop());
  pinnedScope.drop();
  panel.inspectorScope?.drop();
  panel.watchers.clear();
  panel.readings.clear();
  panel.targets.clear();
  panel.commanded.clear();
  panel.collected = null;
  panel.changesLogged.clear();
  panel.inspected = null;
  for (const target of description.targets) panel.targets.set(target.name, { ...target });
  for (const target of panel.targets.values()) {
    target.whole = panel.targets.get(target.part_of) ?? null;
    target.parts = target.parts.map((name) => panel.targets.get(name));
  }
  panel.pinned = kept('pinned').filter((name) => panel.targets.has(name));
  panel.shutGroups = new Set(kept('shut-groups'));
  buildRate();
  buildTop();
  buildTargets();
  buildRing();
  buildSchematic();
  buildObjects();
  buildViews();
  byId('inspector').hidden = true;
}

/** This browser's number, the same for every page of the panel it has open: the program lets a
 *  browser hold only so many streams, or its commands would find no connection left. */
function browserNumber() {
  const drawn = () => Math.floor(Math.random() * Number.MAX_SAFE_INTEGER);
  try {
    if (!localStorage.getItem('browser')) localStorage.setItem('browser', String(drawn()));
    return localStorage.getItem('browser');
  } catch {
    return String(drawn());
  }
}

/** The readings that come at an interval are late once so many of them did not arrive. */
const LATE_READINGS = 2;

function followed() {
  return new Promise((ended) => {
    const stream = new EventSource(`/api/readings?browser=${browserNumber()}`);
    const over = (why) => { stream.close(); ended(why); };
    const data = (event) => JSON.parse(event.data);
    stream.addEventListener('page', (event) => {
      const said = data(event);
      if (said.boot_id !== panel.description.boot_id) return over('the machine\'s server started anew');
      panel.page = said.page;
      setLink('live', `live · ${panel.description.server}`);
      if (panel.rate !== panel.description.at_most_every_ms) askRate();
    });
    stream.addEventListener('readings', (event) => took(data(event)));
    let lastFresh = null;
    stream.addEventListener('fresh', (event) => {
      took(data(event));
      if (panel.standing.size) ask('/api/here', { page: panel.page }, { first: true });
      const now = performance.now();
      const waited = lastFresh === null ? 0 : now - lastFresh;
      lastFresh = now;
      if (waited > LATE_READINGS * panel.description.at_most_every_ms_highest) {
        logged('readings', 'failed', `none arrived for ${(waited / 1000).toFixed(1)} s: the connection to this browser, or the page, stood still`);
      }
    });
    stream.addEventListener('standing_in', (event) => {
      const said = data(event);
      const on = panel.standing.get(said.target);
      if (!on) return;
      if (said.ended) {
        panel.standing.delete(said.target);
        logged(`${said.target} ← toggle by itself`, 'failed', `✗ stopped: the panel program heard nothing from this page for ${(said.silent_ms / 1000).toFixed(1)} s`);
        touched(`standing:${said.target}`), touched('standing');
        return;
      }
      if (on.applied !== null && on.applied !== said.applied) logged(`${said.target} ← toggle by itself`, said.applied ? 'applied' : 'rejected', said.applied ? '✓ its commands are applied again' : '✗ its commands are rejected');
      on.applied = said.applied;
      touched(`standing:${said.target}`), touched('standing');
    });
    stream.addEventListener('ended', (event) => over(data(event).why ?? 'the stream ended'));
    stream.onerror = () => over('the panel program does not answer');
  });
}

async function run() {
  for (;;) {
    try {
      const answer = await fetch('/api/description');
      const description = await answer.json();
      if (!answer.ok) throw new Error(description.why ?? 'the machine\'s server does not answer');
      adopt(description);
      const why = await followed();
      setLink('away', `reconnecting · ${why}`);
    } catch (error) {
      const gone = error instanceof TypeError;
      setLink('away', gone ? 'the panel program does not answer' : `reconnecting · ${error.message}`);
    }
    // What toggled by itself did so for the stream that ended.
    for (const name of [...panel.standing.keys()]) { panel.standing.delete(name); touched(`standing:${name}`), touched('standing'); }
    await sleep(1000);
  }
}

// ---- the person's own settings and keys ----

function setActiveOnly(on) {
  panel.activeOnly = on;
  byId('active-only').setAttribute('aria-pressed', String(on));
  applyFilter();
}

function setTheme(theme) {
  if (theme) document.documentElement.dataset.theme = theme; else delete document.documentElement.dataset.theme;
  const dark = theme ? theme === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches;
  byId('theme').textContent = dark ? 'Light' : 'Dark';
  try { theme ? localStorage.setItem('theme', theme) : localStorage.removeItem('theme'); } catch { /* a private window keeps nothing */ }
}

function setLogOpen(open) {
  byId('log').dataset.open = open;
  byId('log-toggle').setAttribute('aria-expanded', String(open));
}

function wire() {
  const filter = byId('filter');
  filter.addEventListener('input', () => { panel.filter = filter.value; applyFilter(); });
  byId('collect').addEventListener('click', () => collect(!panel.collected));
  byId('active-only').addEventListener('click', () => setActiveOnly(!panel.activeOnly));
  byId('rate').addEventListener('change', (event) => setRate(Number(event.target.value)));
  byId('theme').addEventListener('click', () => {
    const dark = document.documentElement.dataset.theme ? document.documentElement.dataset.theme === 'dark' : matchMedia('(prefers-color-scheme: dark)').matches;
    setTheme(dark ? 'light' : 'dark');
  });
  byId('help-open').addEventListener('click', () => byId('help').showModal());
  byId('log-toggle').addEventListener('click', () => setLogOpen(byId('log').dataset.open !== 'true'));
  try { setTheme(new URLSearchParams(location.search).get('theme') ?? localStorage.getItem('theme')); } catch { /* as above */ }
  const asked = new URLSearchParams(location.search);
  if (asked.get('view')) panel.view = asked.get('view');
  if (asked.get('log') === 'open') setLogOpen(true);
  if (asked.get('filter')) { filter.value = asked.get('filter'); panel.filter = filter.value; }
  if (asked.get('active') === 'only') panel.activeOnly = true, byId('active-only').setAttribute('aria-pressed', 'true');
  setInterval(() => panel.activeOnly && applyFilter(), 1000);
  // What sticks under the top of the page starts below it, and what lies over a view's foot ends
  // above the log, whatever their heights.
  document.body.append(aimedAt);
  document.body.append(notCarriedOut);
  new ResizeObserver(() => document.documentElement.style.setProperty('--top-height', `${byId('top').offsetHeight}px`)).observe(byId('top'));
  new ResizeObserver(() => document.documentElement.style.setProperty('--log-height', `${byId('log').offsetHeight}px`)).observe(byId('log'));

  // A key that is held down presses what it presses once.
  document.addEventListener('keydown', (event) => {
    if (!event.repeat || !(event.key === 'Enter' || event.key === ' ')) return;
    if (event.key === ' ' && event.target.closest?.('input, textarea')) return;
    event.preventDefault();
    event.stopPropagation();
  }, true);

  document.addEventListener('keydown', (event) => {
    const typing = event.target.closest?.('input, select, textarea');
    // One thing per press, the nearest first: leave the field being typed in, clear the
    // filter, give the window back to the page, close what is beside the view.
    if (event.key === 'Escape') {
      if (typing && typing !== filter) {
        typing.blur();
      } else if (filter.value) {
        filter.value = '';
        panel.filter = '';
        applyFilter();
        filter.blur();
      } else if (typing) {
        typing.blur();
      } else if (document.body.dataset.full) {
        fullDrawing(false);
      } else if (panel.inspected) {
        beside([]);
      }
      return;
    }
    if (typing || event.ctrlKey || event.metaKey || event.altKey || byId('help').open) return;
    if (event.key === '?') return byId('help').showModal();
    const views = shownViews();
    if (/^[1-9]$/.test(event.key) && views[Number(event.key) - 1]) return selectView(views[Number(event.key) - 1]);
    if (event.target.closest?.('button, summary, [role="button"]') && (event.key === ' ' || event.key === 'Enter')) return;
    // While the drawing has the window the filter is not on the screen: a letter does nothing.
    if (document.body.dataset.full) return;
    if (event.key === '/' || /^[\p{L}_.]$/u.test(event.key)) {
      selectView('targets');
      filter.focus();
      if (event.key === '/') event.preventDefault();
    }
  });
}

wire();
run();
