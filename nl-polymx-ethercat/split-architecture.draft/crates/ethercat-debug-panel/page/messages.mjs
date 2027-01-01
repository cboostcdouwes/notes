// The messages of `machine.proto`, as the JSON the panel program passes on: what the page makes of
// those it gets, and the ones it sends. Without the DOM, so that `node --test` runs it.

import { whole } from './numbers.mjs';

// ---- what the machine is ----

/** An enum's value as the page has it: `AXIS_STATE_NOT_HOMED` of `AXIS_STATE_` is `not_homed`. One
 *  this interface has no name for comes as a number. */
const named = (value, prefix) => (typeof value === 'string' ? value.slice(prefix.length).toLowerCase() : 'unspecified');

/** A double: JSON has no number for an infinite one or for none, so those come as text. */
const double = (number) => (number === undefined || !Number.isFinite(Number(number)) ? null : Number(number));

/** The page's views, in the order of their tabs; it opens on the first. */
const viewsOf = (hasDrawing, objectAccess) =>
  [hasDrawing && 'schematic', 'targets', 'ring', objectAccess && 'objects'].filter(Boolean);

/** The machine as the page has it, of what the panel program says about itself (`panel.json`), the
 *  machine's `Description`, and its `Welcome`: a server that gives none is not commanded. */
export function machineOf(about, description, welcome) {
  return {
    ...about,
    ...description,
    period_us: Number(description.period_us),
    devices: description.devices.map((device, position) => ({ position, ...device })),
    may_command: welcome.may_command === true,
    views: viewsOf(about.schematic, description.object_access),
  };
}

/** The described targets by name, each with the `whole` it is folded under and its `parts`. One whose
 *  `part_of` names nothing of the machine, or leads back to itself, stands by itself, so the page's
 *  folding always ends. */
export function targetsOf(described) {
  const targets = new Map(described.map((target) => [target.name, {
    name: target.name,
    kind: named(target.kind, 'KIND_'),
    writable: target.writable,
    virtual: target.virtual,
    device: target.device ?? null,
    features: target.features.map((feature) => named(feature, 'AXIS_FEATURE_')),
    limits: Object.fromEntries(target.limits.map(({ quantity, min, max }) => [named(quantity, 'QUANTITY_'), { min: double(min), max: double(max) }])),
    unit: target.unit ?? null,
    codes: target.codes,
    display_group: target.display_group ?? null,
    whole: null,
    parts: [],
  }]));
  const wholes = new Map(described.map((target) => [target.name, targets.has(target.part_of) ? target.part_of : null]));
  for (const [name, target] of targets) {
    const passed = new Set();
    let above = wholes.get(name);
    while (above && above !== name && !passed.has(above)) {
      passed.add(above);
      above = wholes.get(above);
    }
    if (above === name || !wholes.get(name)) continue;
    target.whole = targets.get(wholes.get(name));
    target.whole.parts.push(target);
  }
  return targets;
}

// ---- readings ----

/** A value a target reads: `{boolean}`, `{integer}` as text, `{float}`, null in it for no measurement,
 *  or `{axis}` with its state; null for none. */
function valueOf(value) {
  if (!value) return null;
  if ('boolean' in value) return { boolean: value.boolean };
  if ('integer' in value) return { integer: value.integer };
  if ('float' in value) return { float: double(value.float.value) };
  if ('axis' in value) return { axis: named(value.axis, 'AXIS_STATE_') };
  return null;
}

/** A `Told` as the page has it. `fresh_at` is null while no exchange ever carried the value. */
export const readingOf = ({ target, reading, period }) => ({
  target,
  value: valueOf(reading?.value),
  fresh_at: reading?.fresh_at === undefined ? null : Number(reading.fresh_at),
  period: Number(period),
});

/** What a drawing's element shows of its target: the `level` or the `state` it is coloured by, and the
 *  `text` of a `<text>`, which is none for a level. `value` is null while it is not known, `said` is the
 *  value in words; `meaning` is what the code of a device's state means. */
export function drawnAs(target, value, said, { isCondition = false, isState = false, meaning } = {}) {
  if (target.kind === 'boolean') return { level: value === null ? 'unknown' : !value.boolean ? 'off' : isCondition ? 'raised' : 'on' };
  if (target.kind === 'axis') return { state: value?.axis ?? 'unknown', text: said };
  return { state: isState ? (value && meaning) ?? 'unknown' : undefined, text: said };
}

/** Whether a reading is from before the one the page has: what is read and what is followed come
 *  over two connections, in no order. */
export const isOlder = (told, kept) => kept !== undefined && told.period < kept.period;

/** Takes a stream's text piece by piece and gives the messages whose lines are whole by then. */
export function messagesByLine() {
  let begun = '';
  return (piece) => {
    const lines = (begun + piece).split('\n');
    begun = lines.pop();
    return lines.map((line) => JSON.parse(line));
  };
}

// ---- commands ----

/** A number for a message. JSON has none for what is not finite: it would arrive as 0. */
function finite(number) {
  if (!Number.isFinite(number)) throw new RangeError(`${number} cannot be sent`);
  return number;
}

export const switchTo = (target, on) => ({ target: target.name, value: { boolean: on } });
/** Sets a target to a number of its own kind: an integer as text, with all its digits. */
export const setTo = (target, number) => ({
  target: target.name,
  value: target.kind === 'integer' ? { integer: String(BigInt(number)) } : { float: { value: finite(number) } },
});
/** A command to an axis that is only its name, such as `enable`. */
export const tell = (axis, command) => ({ target: axis.name, value: { axis_command: { [command]: {} } } });
export const moveTo = (axis, position) => ({ target: axis.name, value: { axis_command: { move_to: { position: finite(position) } } } });
/** Has an axis follow a `speed` or a `torque`. */
export const follow = (axis, quantity, number) => ({ target: axis.name, value: { axis_command: { [quantity]: finite(number) } } });

const isStop = ({ value }) => value.axis_command?.stop !== undefined;
export const hasStop = (commands) => commands.some(isStop);

/** Whether commands are collected with the others instead of sent. A stop waits for no group. */
export const isCollected = (commands, collected) => collected !== null && !hasStop(commands);
/** The collected commands as one group, in the order they were made: a move's settings before the move. */
export const together = (collected) => collected.flatMap((one) => one.commands);
/** What is collected once a group had its outcome: what was not applied, with what was collected
 *  meanwhile after it. Null, as when nothing is collected, once all is applied. */
export function leftToSend(group, meanwhile, outcome) {
  if (outcome !== 'applied') return [...group, ...(meanwhile ?? [])];
  return meanwhile?.length ? meanwhile : null;
}

// ---- what came of a call ----

/** What came of a group of commands, of the `Outcome` the server gave it. */
export function outcomeOf({ period, rejection }, commands) {
  if (!rejection) return { outcome: 'applied', period: Number(period) };
  return {
    outcome: period === undefined ? 'not_queued' : 'rejected',
    why: rejection.explanation,
    function_block: rejection.refused?.function_block ?? null,
    // Of several, the one it is for.
    rejected_target: commands.length > 1 ? commands[rejection.command]?.target ?? null : null,
  };
}

/** What a device answered to a read or a write of one of its objects, of its `DeviceReply`. */
export function deviceAnswerOf(reply) {
  if (reply.data !== undefined) return { outcome: 'done', data: bytesIn(reply.data) };
  if (reply.abort !== undefined) {
    return { outcome: 'aborted', why: `the device aborted the transfer with code 0x${reply.abort.toString(16).toUpperCase().padStart(8, '0')}` };
  }
  return { outcome: 'failed', why: reply.failure ?? 'answered without a reply' };
}

/** Bytes as a message has them, and back. */
export const bytesIn = (text) => Array.from(atob(text), (byte) => byte.charCodeAt(0));
export const bytesAsText = (bytes) => btoa(String.fromCharCode(...bytes));

/** The bytes of a text such as `01 0F`; null where it holds none, or anything that is no byte. */
export function bytesTyped(text) {
  const bytes = text.trim().split(/[\s,]+/);
  return bytes.every((byte) => /^(0x)?[0-9a-f]{1,2}$/i.test(byte)) ? bytes.map((byte) => parseInt(byte, 16)) : null;
}

/** A call that was not carried out, of its gRPC status, in a sentence for a person at the machine. */
export function notCarriedOut({ code, message }, panelVersion) {
  const why = {
    Unavailable: 'the machine\'s server does not answer',
    DeadlineExceeded: 'the machine\'s server does not answer',
    FailedPrecondition: `this panel speaks version ${panelVersion} of the interface, which may not command this server`,
    PermissionDenied: 'the server was not started for debugging',
  };
  return { outcome: 'failed', code, why: why[code] ?? message };
}

export function inWords(result) {
  const whose = result.rejected_target ? ` (the command to ${result.rejected_target})` : '';
  switch (result.outcome) {
    case 'applied': return `✓ applied in cycle ${whole(result.period)}`;
    case 'done': return '✓ done';
    case 'rejected': return `✗ rejected: ${result.why}${whose}`;
    case 'not_queued': return `✗ not queued: ${result.why}${whose}`;
    default: return `✗ ${result.why}`;
  }
}
