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
/** A measured value with a number of decimals that does not change from one reading to the next. */
function measured(number) {
  if (Number.isInteger(number)) return whole(number);
  number += 0;
  const size = Math.abs(number);
  const decimals = size >= 1000 ? 1 : size >= 10 ? 2 : 3;
  return grouped(number.toLocaleString('en-US', { minimumFractionDigits: decimals, maximumFractionDigits: decimals }));
}
const words = (name) => String(name).replace(/_/g, ' ');

// What a safety block's state number means, as the interface's description of the message says.
const SAFETY_STATES = ['undefined', 'run', 'stop', 'safe', 'error', 'reset', 'start'];

// ---- what the page knows ----

const panel = {
  description: null,
  targets: new Map(),
  readings: new Map(),
  watchers: new Map(),
  dirty: new Set(),
  drawing: false,
  page: null,
  standing: new Map(),
  view: 'targets',
  filter: '',
  activeOnly: false,
  inspected: null,
  inspectorScope: null,
  drawn: null,
};

/** A set of watchers that can be dropped together, when the part of the page they update goes. */
function scope() {
  const dropped = [];
  return {
    watch(names, update) {
      for (const name of names) {
        if (!panel.watchers.has(name)) panel.watchers.set(name, new Set());
        panel.watchers.get(name).add(update);
        dropped.push(() => panel.watchers.get(name)?.delete(update));
      }
      update();
    },
    drop() {
      dropped.splice(0).forEach((drop) => drop());
    },
  };
}
let pageScope = scope();

function touched(name) {
  panel.dirty.add(name);
  if (panel.drawing) return;
  panel.drawing = true;
  requestAnimationFrame(() => {
    panel.drawing = false;
    const names = [...panel.dirty];
    panel.dirty.clear();
    const updates = new Set();
    for (const name of names) for (const update of panel.watchers.get(name) ?? []) updates.add(update);
    updates.forEach((update) => update());
  });
}

const reading = (name) => panel.readings.get(name);
const valueOf = (name) => reading(name)?.value ?? null;
const levelOf = (name) => valueOf(name)?.digital;
const part = (target, key) => `${target.name}.${panel.description.names.axis_part[key]}`;

/** `unseen`: nothing arrived yet. `never`: no exchange ever carried it. `stale` or `fresh`. */
function freshness(name) {
  const read = reading(name);
  if (!read) return 'unseen';
  if (read.freshAt === null || read.freshAt === undefined) return 'never';
  return read.period - read.freshAt > 2 ? 'stale' : 'fresh';
}
const known = (name) => ['fresh', 'stale'].includes(freshness(name)) && valueOf(name) !== null;

function took(told, isChange) {
  const before = panel.readings.get(told.target);
  const same = before && JSON.stringify(before.value) === JSON.stringify(told.value);
  const changedAt = before && !same ? Date.now() : before?.changedAt ?? 0;
  panel.readings.set(told.target, { value: told.value, freshAt: told.fresh_at, period: told.period, changedAt });
  if (!same || !isChange || !before) touched(told.target);
}

const isCondition = (target) => target.kind === 'digital_in' && target.virtual && target.device !== null;
const isWritten = (target) => ['digital_out', 'number_out', 'axis'].includes(target.kind);
const raised = (target) => isCondition(target) && levelOf(target.name) === true;

// ---- giving commands ----

function show(feedback, state, text) {
  if (!feedback) return;
  clearTimeout(feedback.fading);
  feedback.dataset.state = state;
  feedback.textContent = text;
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

async function ask(path, body) {
  try {
    const answer = await fetch(path, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify(body),
    });
    return await answer.json();
  } catch {
    return { outcome: 'failed', why: 'the panel program does not answer' };
  }
}

/** Gives one group of commands, shows what came of it beside the control and in the log. */
async function give(commands, feedback, what) {
  show(feedback, 'pending', 'given, waiting for its outcome…');
  const result = await ask('/api/commands', { commands });
  show(feedback, result.outcome, inWords(result));
  logged(what, result.outcome, inWords(result));
  return result;
}

function logged(what, state, came) {
  const now = new Date();
  const when = `${now.toLocaleTimeString('en-GB')}.${String(now.getMilliseconds()).padStart(3, '0')}`;
  const line = el('li', { 'data-state': state },
    el('span', { class: 'when', text: when }), el('span', { class: 'what', text: what }), el('span', { class: 'came', text: came }));
  const lines = byId('log-lines');
  lines.prepend(line);
  while (lines.childElementCount > 500) lines.lastElementChild.remove();
  const last = byId('log-last');
  last.textContent = `${what}   ${came}`;
  last.dataset.state = state;
}

// ---- pieces of a target ----

function lamp(scoped, target) {
  const made = el('span', { class: 'lamp', role: 'img' });
  scoped.watch([target.name], () => {
    const level = !known(target.name) ? 'unknown' : !levelOf(target.name) ? 'off' : isCondition(target) ? 'raised' : 'on';
    made.dataset.level = level;
    made.setAttribute('aria-label', level);
  });
  return made;
}

function valueText(target) {
  const value = valueOf(target.name);
  if (!known(target.name)) return null;
  if ('digital' in value) return [value.digital ? 'on' : 'off', null];
  if ('number' in value) {
    const meaning = target.codes.find((code) => code.code === value.number);
    return [whole(value.number), meaning ? null : unitWords(target.unit), meaning?.text];
  }
  if ('measurement' in value) return value.measurement === null ? ['none', null] : [measured(value.measurement), unitWords(target.unit)];
  if ('axis' in value) return [words(value.axis), null];
  if ('safety_block' in value) return [SAFETY_STATES[value.safety_block.state] ?? `state ${value.safety_block.state}`, null];
  return null;
}

// A unit that starts with a number is a scale of the value: "12 × 0.1 %" reads as one number, "12 0.1 %" as two.
function unitWords(unit) {
  return unit && /^\d/.test(unit) ? `× ${unit}` : unit;
}

/** The target's value as text that keeps its place: unit beside it, a mark where it is not fresh. */
function liveValue(scoped, target) {
  const number = el('span');
  const unit = el('span', { class: 'unit' });
  const made = el('span', { class: 'w-value' }, number, unit);
  let shown = null;
  let hadValue = false;
  scoped.watch([target.name], () => {
    const text = valueText(target);
    made.dataset.known = text !== null;
    const next = text ? text[0] : freshness(target.name) === 'never' ? 'never read' : '—';
    unit.textContent = text?.[1] ?? '';
    if (text?.[2]) made.title = text[2]; else made.removeAttribute('title');
    if (next !== shown) {
      // A value that takes the place of another is marked for a moment; the first one is not.
      if (hadValue && text) {
        made.classList.remove('changed');
        void made.offsetWidth;
        made.classList.add('changed');
      }
      number.textContent = next;
      shown = next;
      hadValue ||= text !== null;
    }
  });
  return made;
}

function staleTag(scoped, names, root) {
  const tag = el('span', { class: 'tag', hidden: true });
  scoped.watch(names, () => {
    const worst = names.map(freshness).includes('stale') ? 'stale' : 'fresh';
    root.dataset.fresh = worst;
    tag.hidden = worst !== 'stale';
    tag.dataset.kind = 'stale';
    tag.textContent = 'stale';
    tag.title = 'No exchange with the ring carried this in the last cycles: it is the last value that did.';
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
  const low = limits.min === null ? '−∞' : whole(limits.min);
  const high = limits.max === null ? '∞' : whole(limits.max);
  return `${low} … ${high}`;
}

function numberField(limits, label) {
  return el('input', {
    class: 'num', type: 'number', step: 1, inputmode: 'numeric', 'aria-label': label,
    min: limits?.min ?? undefined, max: limits?.max ?? undefined, disabled: !panel.description.may_command,
  });
}

/** Why what is typed in a field cannot be sent, in words; null when it can. */
function notSendable(field) {
  if (field.value === '') return field.validity.badInput ? 'that is not a number' : 'type a number first';
  const number = Number(field.value);
  if (!Number.isInteger(number)) return 'a whole number is needed';
  const low = field.min === '' ? null : Number(field.min);
  const high = field.max === '' ? null : Number(field.max);
  if ((low !== null && number < low) || (high !== null && number > high)) {
    return `${whole(number)} is outside ${limitsHint({ min: low, max: high })}`;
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
    act(Number(field.value));
  };
  button.addEventListener('click', run);
  field.addEventListener('keydown', (event) => event.key === 'Enter' && run());
  field.addEventListener('input', () => field.removeAttribute('aria-invalid'));
}

// ---- a level that toggles by itself ----

function standIn(scoped, target, feedback) {
  const every = el('input', { class: 'num narrow', type: 'number', min: 10, step: 10, value: 100, 'aria-label': `Toggle ${target.name} every so many milliseconds` });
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
  start.addEventListener('click', async () => {
    const on = panel.standing.get(target.name);
    const every_ms = on ? 0 : Math.max(10, Number(every.value) || 100);
    const answer = await ask('/api/stand_in', { page: panel.page, target: target.name, every_ms });
    if (answer.outcome === 'failed') {
      show(feedback, 'failed', inWords(answer));
      return;
    }
    if (every_ms) panel.standing.set(target.name, { every_ms, applied: null });
    else panel.standing.delete(target.name);
    logged(`${target.name} ← toggle by itself`, 'note', every_ms ? `every ${every_ms} ms, until stopped or this page closes` : 'stopped');
    touched(key), touched('standing');
  });
  start.disabled = !panel.description.may_command;
  return { opener, row };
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
  const up = el('span', { class: 'fold-raised', hidden: true });
  const isLevel = part.kind.startsWith('digital');
  const made = el('details', { class: 'fold', 'data-fold': part.name },
    el('summary', {}, isLevel ? lamp(scoped, part) : '', el('span', { class: 'w-name', text: part.name }),
      el('span', { class: 'hint', text: words(part.kind) }), el('span', { class: 'w-spacer' }), up, isLevel ? '' : liveValue(scoped, part)),
    widget(scoped, part));
  made.dataset.search = inside.map((one) => one.name).join(' ').toLowerCase();
  const conditions = inside.filter(isCondition);
  scoped.watch(conditions.map((one) => one.name), () => {
    const now = conditions.filter(raised);
    up.hidden = now.length === 0;
    up.textContent = `${now.length} raised`;
    made.dataset.raised = now.length > 0;
  });
  return made;
}

function partRow(scoped, target) {
  const feedback = el('div', { class: 'fb', role: 'status' });
  const under = [];
  return [el('div', { class: 'part' }, controlFor(scoped, target, feedback, under)), under, feedback];
}

function conditionChip(scoped, target) {
  const chip = el('span', { class: 'chip', text: nameUnder(target) ?? target.name, title: `${target.name}: a condition its device reports` });
  scoped.watch([target.name], () => { chip.dataset.raised = raised(target); });
  return chip;
}

/** The line of one target: what it reads, and what can be given to it. What belongs under the
 *  line is put in `under`. */
function controlFor(scoped, target, feedback, under = []) {
  const name = shortName(target);
  const spacer = el('span', { class: 'w-spacer' });
  const may = panel.description.may_command;
  if (target.kind === 'digital_in') {
    return [lamp(scoped, target), name, spacer, liveValue(scoped, target)];
  }
  if (target.kind === 'digital_out') {
    const flip = el('button', { class: 'switch', type: 'button', role: 'switch', disabled: !may, 'aria-label': `Switch ${target.name}` });
    scoped.watch([target.name], () => flip.setAttribute('aria-checked', known(target.name) ? String(levelOf(target.name)) : 'mixed'));
    flip.addEventListener('click', () => {
      const to = !levelOf(target.name);
      give([{ target: target.name, value: { digital: to } }], feedback, `${target.name} ← ${to ? 'on' : 'off'}`);
    });
    const standing = standIn(scoped, target, feedback);
    under.push(standing.row);
    return [flip, name, spacer, standing.opener, liveValue(scoped, target)];
  }
  if (target.kind === 'number_out') {
    const limits = target.limits.value;
    const field = numberField(limits, `A value for ${target.name}`);
    const set = el('button', { class: 'btn small', type: 'button', text: 'Set', disabled: !may });
    giving(field, set, feedback, (number) => give([{ target: target.name, value: { number } }], feedback, `${target.name} ← ${whole(number)}`));
    field.placeholder = 'a new value';
    const range = limitsHint(limits);
    under.push(el('div', { class: 'w-sub' }, field, set, range && el('span', { class: 'hint', text: `within ${range}${target.unit ? ` ${target.unit}` : ''}` })));
    return [name, spacer, liveValue(scoped, target)];
  }
  if (target.kind === 'safety_block') {
    const state = el('span', { class: 'state' });
    const diagnosis = el('span', { class: 'hint' });
    scoped.watch([target.name], () => {
      const block = valueOf(target.name)?.safety_block;
      const word = known(target.name) && block ? SAFETY_STATES[block.state] ?? `state ${block.state}` : freshness(target.name) === 'never' ? 'never read' : '—';
      state.textContent = word;
      state.dataset.state = word;
      diagnosis.textContent = known(target.name) && block ? `diagnosis 0x${block.diag.toString(16).toUpperCase().padStart(4, '0')}` : '';
    });
    return [name, spacer, diagnosis, state];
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
  return el('span', { class: 'readout' }, el('span', { class: 'label', text: label }), liveValue(scoped, target));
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
    reset_fault: command('Reset fault', 'reset_fault'), hold: command('Hold', 'hold'), resume: command('Resume', 'resume'),
    stop: command('STOP', 'stop', 'stop'),
  };
  // In which states a command has something to do. The others stay usable: the machine decides.
  const likely = {
    enable: ['disabled'], disable: ['not_homed', 'idle', 'homing', 'moving', 'error'], home: ['not_homed', 'idle'],
    reset_fault: ['error'], hold: ['moving'], stop: ['moving', 'homing'],
  };
  const position = the('position');
  const travel = axis.limits.position;
  const hasTravel = travel && travel.min !== null && travel.max !== null && travel.max > travel.min;
  const at = el('div', { class: 'travel-at' });
  const fill = el('div', { class: 'travel-fill' });
  const end = el('div', { class: 'travel-end', hidden: true, title: 'Where its move ends' });
  const along = (value) => `${Math.min(100, Math.max(0, ((value - travel.min) / (travel.max - travel.min)) * 100))}%`;
  const bar = hasTravel && position ? el('div', { class: 'travel' },
    el('div', { class: 'travel-bar', role: 'img', 'aria-label': `Where ${axis.name} is in its travel` }, fill, at, end),
    el('div', { class: 'travel-scale' }, el('span', { text: whole(travel.min) }), el('span', { text: `travel, ${axis.unit ?? 'in the drive\'s units'}` }), el('span', { text: whole(travel.max) }))) : null;

  const watched = [axis.name, ...taken.map((one) => one.name)];
  scoped.watch(watched, () => {
    const now = known(axis.name) ? valueOf(axis.name).axis : null;
    state.textContent = now ? words(now) : freshness(axis.name) === 'never' ? 'never read' : '—';
    state.dataset.state = now ?? 'unknown';
    const held = the('held') && levelOf(the('held').name) === true;
    if (held) state.textContent += ', held';
    for (const [key, button] of Object.entries(buttons)) {
      const fits = key === 'resume' ? held : !now || likely[key].includes(now);
      button.classList.toggle('unlikely', !fits && key !== 'stop');
      button.title = fits ? '' : `The axis is ${words(now)}: this will probably be refused. The machine decides.`;
    }
    if (bar) {
      const where = known(position.name) ? valueOf(position.name).measurement : null;
      at.hidden = where === null;
      fill.hidden = where === null;
      if (where !== null) { at.style.left = along(where); fill.style.width = along(where); }
      const moveEnd = the('move_end');
      const to = moveEnd && known(moveEnd.name) ? valueOf(moveEnd.name).measurement : null;
      end.hidden = to === null;
      if (to !== null) end.style.left = along(to);
    }
  });

  const head = el('div', { class: 'axis-head' }, el('span', { class: 'w-name', text: axis.name }), state, staleTag(scoped, watched, root),
    el('div', { class: 'axis-read' },
      position && readout(scoped, 'position', position), the('speed') && readout(scoped, 'speed', the('speed')),
      the('torque') && readout(scoped, 'torque', the('torque'))));

  const moves = axis.features.includes('positioning');
  const to = numberField(travel, `A position for ${axis.name}`);
  to.placeholder = limitsHint(travel) ?? 'position';
  const go = el('button', { class: 'btn primary', type: 'button', text: 'Move to', disabled: !may });
  giving(to, go, feedback, (number) => give([{ target: axis.name, value: { axis_command: { move_to: { position: number } } } }], feedback, `${axis.name} ← move to ${whole(number)}`));
  const span = hasTravel ? travel.max - travel.min : 1000;
  const step = el('input', { class: 'num narrow', type: 'number', min: 1, step: 1, value: Math.max(1, 10 ** Math.floor(Math.log10(span / 20))), 'aria-label': `The size of a step of ${axis.name}` });
  const by = (sign) => el('button', {
    class: 'btn', type: 'button', text: sign > 0 ? '+ step' : '− step', disabled: !may,
    onclick: () => {
      const distance = sign * Math.max(1, Math.round(Number(step.value) || 1));
      give([{ target: axis.name, value: { axis_command: { move_by: { distance } } } }], feedback, `${axis.name} ← move by ${whole(distance)}`);
    },
  });
  const setting = (key, label) => {
    const target = the(key);
    if (!target) return null;
    const field = numberField(target.limits.value, `${label} of ${axis.name}`);
    field.classList.add('narrow');
    field.placeholder = 'new';
    field.title = limitsHint(target.limits.value) ? `within ${limitsHint(target.limits.value)}` : '';
    const set = el('button', { class: 'btn small', type: 'button', text: 'Set', disabled: !may });
    giving(field, set, feedback, (number) => give([{ target: target.name, value: { number } }], feedback, `${target.name} ← ${whole(number)}`));
    return el('div', { class: 'row setting' }, el('label', { text: label }), liveValue(scoped, target), field, set);
  };
  const following = (key, label, limits) => {
    const field = numberField(null, `${label} for ${axis.name} to follow`);
    field.placeholder = limits?.max ? `± ${whole(limits.max)}` : label;
    const follow = el('button', { class: 'btn small', type: 'button', text: `Follow ${label}`, disabled: !may });
    giving(field, follow, feedback, (number) => give([{ target: axis.name, value: { axis_command: { [key]: number } } }], feedback, `${axis.name} ← follow ${label} ${whole(number)}`));
    return el('div', { class: 'row' }, field, follow);
  };

  const code = the('fault_code');
  const faultText = el('span', { class: 'fault-text' });
  if (code) scoped.watch([code.name], () => {
    const number = known(code.name) ? valueOf(code.name).number : 0;
    const meaning = code.codes.find((one) => one.code === number);
    faultText.textContent = number ? `fault 0x${number.toString(16).toUpperCase()}${meaning ? `: ${meaning.text}` : ''}` : '';
    faultText.title = number ? `${code.name} reads ${number}` : '';
  });
  // A level the axis reports: its lamp says it; words are added only where it is not known.
  const flag = (key, label) => {
    const target = the(key);
    if (!target) return null;
    const unknown = el('span', { class: 'hint' });
    scoped.watch([target.name], () => { unknown.textContent = known(target.name) ? '' : freshness(target.name) === 'never' ? '(the drive does not tell)' : '(not known yet)'; });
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
  const reports = el('div', { class: 'axis-reports' }, flag('held', 'held'), flag('safe_torque_off', 'safe torque off'), faultText,
    el('span', { class: 'axis-conditions' }, conditions.map((one) => conditionChip(scoped, one))));

  root.append(head, bar ?? '', reports, feedback, body, partsOf(scoped, axis, [...taken, ...conditions]) ?? '');
  return root;
}

function widget(scoped, target) {
  const made = target.kind === 'axis' ? axisWidget(scoped, target) : plainWidget(scoped, target);
  made.dataset.target = target.name;
  return made;
}

// ---- the list of targets, in groups ----

function groupOf(target) {
  const description = panel.description;
  const hasAxis = target.kind === 'axis';
  if (target.display_group) return { key: `group:${target.display_group}`, title: target.display_group, order: hasAxis ? 0 : 1 };
  if (target.device !== null) {
    const device = description.devices[target.device];
    return { key: `device:${target.device}`, title: device?.name ?? 'Device', sub: `ring position ${target.device}`, order: hasAxis ? 0 : 2, at: target.device };
  }
  if (hasAxis) return { key: 'axes', title: 'Axes', sub: 'on no single device', order: 0, at: -1 };
  if (target.name.startsWith(description.names.bus.prefix)) return { key: 'cycle', title: 'Ring and cycle', sub: 'every machine has these', order: 5 };
  const block = target.name.split('.')[0];
  if (target.name.includes('.') && description.function_blocks.includes(block)) return { key: `block:${block}`, title: block, sub: 'function block', order: 3 };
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
      const made = widget(pageScope, target);
      made.dataset.search = [target.name, ...below(target).map((one) => one.name), group.title, group.sub ?? '', words(target.kind)].join(' ').toLowerCase();
      return made;
    }));
    const count = el('span', { class: 'group-count' });
    view.append(el('details', { class: 'group', open: true, 'data-count': group.targets.length },
      el('summary', {}, el('span', { class: 'group-title', text: group.title }), group.sub && el('span', { class: 'group-sub', text: group.sub }), count),
      body));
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
  let any = false;
  for (const group of document.querySelectorAll('#view-targets .group')) {
    let visible = 0;
    for (const made of group.querySelectorAll(':scope > .group-body > .w')) {
      const target = panel.targets.get(made.dataset.target);
      const matches = terms.every((term) => made.dataset.search.includes(term)) && (!panel.activeOnly || isActive(target));
      made.hidden = !matches;
      if (matches) visible += 1;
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
    const total = Number(group.dataset.count);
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
  document.title = `${description.machine} · debug panel`;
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
  const failed = panel.targets.get(names.exchange_failed);
  if (failed) {
    const text = el('b', { class: 'plain' });
    const light = el('span', { class: 'lamp', role: 'img' });
    const made = el('span', { class: 'stat', title: failed.name }, light, text);
    pageScope.watch([failed.name], () => {
      const now = levelOf(failed.name);
      text.textContent = now === undefined ? 'ring —' : now ? 'exchange failed' : 'ring exchanging';
      light.dataset.level = now === undefined ? 'unknown' : now ? 'raised' : 'on';
      made.dataset.level = now ? 'fault' : '';
    });
    bus.append(made);
  }
  bus.append(el('span', { class: 'stat', title: 'The period of the cycle' }, el('span', { text: 'cycle' }), el('b', { text: `${whole(description.period_us)} us` })));
  // Whatever else the machine tells about its ring and cycle, by kind and unit: a level that is
  // on, a count that is not zero and a time over half the cycle's period are marked.
  for (const target of panel.targets.values()) {
    if (!target.name.startsWith(names.prefix) || target === failed || target.whole) continue;
    const label = el('span', { text: words(target.name.slice(names.prefix.length)) });
    const isLevel = target.kind.startsWith('digital');
    const value = isLevel ? lamp(pageScope, target) : el('b');
    const made = el('span', { class: 'stat', title: target.name }, isLevel ? [value, label] : [label, value]);
    pageScope.watch([target.name], () => {
      if (isLevel) {
        made.dataset.level = levelOf(target.name) ? 'attention' : '';
        return;
      }
      const text = known(target.name) ? valueText(target) : null;
      value.textContent = text ? [text[0], text[1]].filter(Boolean).join(' ') : '—';
      const number = valueOf(target.name)?.number ?? valueOf(target.name)?.measurement ?? 0;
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

  const toggling = byId('standing');
  pageScope.watch(['standing'], () => {
    toggling.hidden = panel.standing.size === 0;
    toggling.replaceChildren(el('span', { class: 'beat' }), el('span', { text: 'toggling by itself:' }),
      ...[...panel.standing].map(([name, on]) => el('button', {
        class: 'chip', type: 'button', text: `${name} every ${on.every_ms} ms`, title: 'Show it in the list',
        'data-rejected': on.applied === false, onclick: () => reveal(name),
      })));
  });

  const strip = byId('raised');
  const conditions = [...panel.targets.values()].filter(isCondition);
  pageScope.watch(conditions.map((one) => one.name), () => {
    const up = conditions.filter(raised);
    strip.hidden = up.length === 0;
    strip.replaceChildren(el('span', { class: 'raised-title', text: `${up.length} raised` }),
      ...up.map((one) => el('button', { class: 'chip', type: 'button', 'data-raised': 'true', text: one.name, title: 'Show it in the list', onclick: () => reveal(one.name) })));
    if (panel.activeOnly) applyFilter();
  });
}

function setLink(state, text) {
  document.body.dataset.link = state;
  byId('link').dataset.state = state;
  byId('link-text').textContent = text;
}

const VIEWS = [
  ['targets', 'Targets', () => true, () => [...panel.targets.values()].filter((one) => !one.whole).length],
  ['ring', 'Ring', () => true, () => panel.description.devices.length],
  ['schematic', 'Schematic', () => panel.description.schematic, () => ''],
  ['objects', 'Objects', () => panel.description.object_access, () => ''],
];
const shownViews = () => VIEWS.filter(([, , offered]) => offered());

function buildViews() {
  const nav = byId('views');
  nav.replaceChildren(...shownViews().map(([key, title, , count], at) =>
    el('button', { type: 'button', role: 'tab', 'data-view': key, title: `${title} (${at + 1})`, onclick: () => selectView(key) }, title, el('span', { class: 'count', text: count() }))));
  if (!shownViews().some(([key]) => key === panel.view)) panel.view = 'targets';
  selectView(panel.view);
}

function selectView(view) {
  panel.view = view;
  for (const [key] of VIEWS) byId(`view-${key}`).hidden = key !== view;
  for (const tab of byId('views').children) tab.setAttribute('aria-selected', String(tab.dataset.view === view));
  byId('inspector').hidden = !panel.inspected || !['ring', 'schematic'].includes(view);
}

// ---- the selected target, beside the ring and the schematic ----

function inspect(name) {
  const target = panel.targets.get(name);
  const owner = target ? widgetOwner(target) : null;
  panel.inspectorScope?.drop();
  const aside = byId('inspector');
  const everywhere = (selector) => [...document.querySelectorAll(selector), ...(panel.drawn?.querySelectorAll(selector) ?? [])];
  everywhere('[data-selected="true"]').forEach((one) => delete one.dataset.selected);
  if (!owner) {
    panel.inspected = null;
    aside.hidden = true;
    return;
  }
  panel.inspected = owner.name;
  panel.inspectorScope = scope();
  const close = el('button', { class: 'btn quiet small', type: 'button', text: '✕', 'aria-label': 'Close', onclick: () => inspect(null) });
  const inList = el('button', { class: 'btn quiet small', type: 'button', text: 'show in the list', onclick: () => reveal(owner.name) });
  aside.replaceChildren(el('div', { class: 'inspector-head' }, el('span', { text: groupOf(owner).title }), inList, close), widget(panel.inspectorScope, owner));
  aside.hidden = !['ring', 'schematic'].includes(panel.view);
  everywhere(`[data-shows="${CSS.escape(owner.name)}"], svg [data-target="${CSS.escape(name)}"]`).forEach((one) => { one.dataset.selected = 'true'; });
}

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
    const up = el('div', { class: 'device-raised', hidden: true });
    const card = el('div', { class: 'device' });
    pageScope.watch(conditions.map((one) => one.name), () => {
      const now = conditions.filter(raised);
      card.dataset.raised = now.length > 0;
      up.hidden = now.length === 0;
      up.replaceChildren(...now.map((one) => el('button', { class: 'chip', type: 'button', 'data-raised': 'true', text: one.name, onclick: () => inspect(one.name) })));
    });
    const rows = wholes.map((target) => {
      const row = el('button', { class: 'mini', type: 'button', 'data-shows': target.name, title: 'Show this target', onclick: () => inspect(target.name) });
      const isLevel = target.kind.startsWith('digital');
      row.append(isLevel ? lamp(pageScope, target) : '', el('span', { class: 'w-name', text: target.name }), el('span', { class: 'w-spacer' }), isLevel ? '' : liveValue(pageScope, target));
      staleTag(pageScope, [target.name], row);
      return row;
    });
    const identity = `vendor 0x${device.vendor.toString(16).toUpperCase()} · product 0x${device.product.toString(16).toUpperCase()} · revision 0x${device.revision.toString(16).toUpperCase()}`;
    card.append(
      el('div', { class: 'device-head' }, el('span', { class: 'device-pos', text: device.position, title: 'Its position in the ring' }), el('span', { class: 'device-name', text: device.name })),
      el('div', { class: 'device-id', text: identity }), up,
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
  if (!panel.description.schematic) return;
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
  view.append(frame);
}

function bindShape(shape, target) {
  shape.setAttribute('tabindex', '0');
  shape.setAttribute('role', 'button');
  const pick = () => inspect(target.name);
  shape.addEventListener('click', pick);
  shape.addEventListener('keydown', (event) => (event.key === 'Enter' || event.key === ' ') && (event.preventDefault(), pick()));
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
  pageScope.watch([...new Set([target.name, mover?.name ?? target.name])], () => {
    const fresh = freshness(target.name);
    shape.dataset.fresh = fresh === 'unseen' ? 'never' : fresh;
    const value = known(target.name) ? valueOf(target.name) : null;
    const text = valueText(target);
    const said = text ? `${text[0]}${text[1] ? ` ${text[1]}` : ''}` : fresh === 'never' ? 'never read' : '—';
    if (title) title.textContent = `${target.name}: ${said}`;
    if (target.kind.startsWith('digital')) shape.dataset.level = value === null ? 'unknown' : !value.digital ? 'off' : isCondition(target) ? 'raised' : 'on';
    else if (target.kind === 'axis') shape.dataset.state = value?.axis ?? 'unknown';
    else if (target.kind === 'safety_block') shape.dataset.state = value ? SAFETY_STATES[value.safety_block.state] ?? 'unknown' : 'unknown';
    else if (isText) shape.textContent = shape.dataset.unit === 'none' && text ? text[0] : said;
    if (moves) {
      const read = known(mover.name) ? valueOf(mover.name) : null;
      const at = read?.measurement ?? read?.number ?? null;
      if (at !== null) {
        const along = Math.min(1, Math.max(0, (at - range.min) / (range.max - range.min)));
        shape.setAttribute('transform', `translate(${along * travel[0]} ${along * travel[1]}) ${base}`.trim());
      }
    }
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
    const answer = await ask('/api/object/read', which());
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
    const answer = await ask('/api/object/write', { ...which(), data: bytes });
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
  pageScope.drop();
  panel.inspectorScope?.drop();
  pageScope = scope();
  panel.watchers.clear();
  panel.readings.clear();
  panel.targets.clear();
  panel.inspected = null;
  for (const target of description.targets) panel.targets.set(target.name, { ...target });
  for (const target of panel.targets.values()) {
    target.whole = panel.targets.get(target.part_of) ?? null;
    target.parts = target.parts.map((name) => panel.targets.get(name));
  }
  buildTop();
  buildTargets();
  buildRing();
  buildSchematic();
  buildObjects();
  buildViews();
  byId('inspector').hidden = true;
}

function followed() {
  return new Promise((ended) => {
    const stream = new EventSource('/api/readings');
    const over = (why) => { stream.close(); ended(why); };
    const data = (event) => JSON.parse(event.data);
    stream.addEventListener('page', (event) => {
      const said = data(event);
      if (said.boot_id !== panel.description.boot_id) return over('the machine\'s server started anew');
      panel.page = said.page;
      setLink('live', `live · ${panel.description.server}`);
    });
    stream.addEventListener('readings', (event) => data(event).forEach((told) => took(told, true)));
    stream.addEventListener('fresh', (event) => data(event).forEach((told) => took(told, false)));
    stream.addEventListener('standing_in', (event) => {
      const said = data(event);
      const on = panel.standing.get(said.target);
      if (!on) return;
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
    document.querySelectorAll('.w, .mini').forEach((made) => { made.dataset.fresh = 'stale'; });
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
  byId('active-only').addEventListener('click', () => setActiveOnly(!panel.activeOnly));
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

  document.addEventListener('keydown', (event) => {
    const typing = event.target.closest?.('input, select, textarea');
    if (event.key === 'Escape') {
      if (typing === filter || !typing) {
        filter.value = '';
        panel.filter = '';
        applyFilter();
      }
      typing?.blur();
      if (panel.inspected && !typing) inspect(null);
      return;
    }
    if (typing || event.ctrlKey || event.metaKey || event.altKey || byId('help').open) return;
    if (event.key === '?') return byId('help').showModal();
    const views = shownViews();
    if (/^[1-9]$/.test(event.key) && views[Number(event.key) - 1]) return selectView(views[Number(event.key) - 1][0]);
    if (event.target.closest?.('button, summary, [role="button"]') && (event.key === ' ' || event.key === 'Enter')) return;
    if (event.key === '/' || /^[\p{L}_.]$/u.test(event.key)) {
      selectView('targets');
      filter.focus();
      if (event.key === '/') event.preventDefault();
    }
  });
}

wire();
run();
