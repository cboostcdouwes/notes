// What the page decides without the DOM: `node --test crates/ethercat-debug-panel/tests/`.

import assert from 'node:assert/strict';
import { test } from 'node:test';
import * as messages from '../page/messages.mjs';
import { neat, notSendable, numberIn, step } from '../page/numbers.mjs';

const FREE = { min: null, max: null };
const AXIS = { name: 'Sled', kind: 'axis' };
const [LAMP, COUNT, LEVEL] = [{ name: 'Lamp', kind: 'boolean' }, { name: 'Count', kind: 'integer' }, { name: 'Level', kind: 'float' }];
const SPEED = { name: 'Sled.move_speed', kind: 'float' };
const [LOWEST, HIGHEST] = [-(2n ** 63n), 2n ** 63n - 1n];

/** A message as it arrives at the panel program. */
const sent = (command) => JSON.parse(JSON.stringify(command));
const collected = (...commands) => ({ commands });
const described = (name, more = {}) => ({ name, kind: 'KIND_FLOAT', writable: false, virtual: false, features: [], limits: [], codes: [], ...more });

test('each control sends its own command, with its value in the kind its target takes', () => {
  const axisCommand = (is) => ({ target: AXIS.name, value: { axis_command: is } });
  const table = [
    [messages.switchTo(LAMP, true), { target: 'Lamp', value: { boolean: true } }],
    [messages.switchTo(LAMP, false), { target: 'Lamp', value: { boolean: false } }],
    [messages.setTo(COUNT, 40n), { target: 'Count', value: { integer: '40' } }],
    [messages.setTo(LEVEL, 40), { target: 'Level', value: { float: { value: 40 } } }],
    [messages.setTo(LEVEL, -0.5), { target: 'Level', value: { float: { value: -0.5 } } }],
    [messages.moveTo(AXIS, 0), axisCommand({ move_to: { position: 0 } })],
    [messages.moveTo(AXIS, -12.5), axisCommand({ move_to: { position: -12.5 } })],
    [messages.follow(AXIS, 'speed', 7), axisCommand({ speed: 7 })],
    [messages.follow(AXIS, 'torque', -3), axisCommand({ torque: -3 })],
    ...['enable', 'disable', 'home', 'stop', 'hold', 'resume', 'reset_fault'].map((name) => [messages.tell(AXIS, name), axisCommand({ [name]: {} })]),
  ];
  for (const [command, message] of table) assert.deepEqual(sent(command), message);
});

test('no command is made of a number that is none: its message would say 0', () => {
  for (const none of [NaN, Infinity, -Infinity, undefined, null]) {
    for (const make of [() => messages.moveTo(AXIS, none), () => messages.follow(AXIS, 'speed', none), () => messages.setTo(LEVEL, none), () => messages.setTo(COUNT, none)]) {
      assert.throws(make, `${none}`);
    }
  }
  assert.throws(() => messages.setTo(COUNT, 1.5));
});

test('an integer is typed, sent and read with all its digits, up to both ends of 64 bits', () => {
  for (const integer of [LOWEST, -40n, 0n, 2n ** 53n + 1n, HIGHEST]) {
    const text = String(integer);
    assert.equal(notSendable(text, 'integer', FREE), null, text);
    const { value } = sent(messages.setTo(COUNT, numberIn(text, 'integer')));
    assert.equal(value.integer, text);
    assert.deepEqual(messages.readingOf({ target: 'Count', reading: { value }, period: '1' }).value, { integer: text });
  }
});

test('what is typed is sent only where it is a number of the kind and within the limits', () => {
  const table = [
    ['', 'float', FREE, false], ['', 'integer', FREE, false],
    ['1.5', 'float', FREE, true], ['1.5', 'integer', FREE, false], ['1e3', 'float', FREE, true], ['1e3', 'integer', FREE, false],
    ['1e999', 'float', FREE, false], ['-1e999', 'float', FREE, false], ['abc', 'float', FREE, false],
    [String(HIGHEST + 1n), 'integer', FREE, false], [String(LOWEST - 1n), 'integer', FREE, false],
    ...['integer', 'float'].flatMap((kind) => [['-1', false], ['0', true], ['10', true], ['11', false]].map(([text, may]) => [text, kind, { min: 0, max: 10 }, may])),
    ['-5', 'float', { min: null, max: 10 }, true], ['500', 'float', { min: 0, max: null }, true],
  ];
  for (const [text, takes, limits, may] of table) assert.equal(notSendable(text, takes, limits) === null, may, `${text} as ${takes}`);
});

test('a position pointed at is within the travel and no further than a pixel from the pointer', () => {
  for (let round = 0; round < 1000; round += 1) {
    const min = (Math.random() - 0.5) * 1e6;
    const limits = { min, max: min + Math.random() * 1e6 + 1 };
    const perPixel = (limits.max - limits.min) / (50 + Math.random() * 2000);
    const at = limits.min + (Math.random() * 1.2 - 0.1) * (limits.max - limits.min);
    const to = neat(at, perPixel, limits);
    assert.ok(to >= limits.min && to <= limits.max, `${to}`);
    const within = Math.min(limits.max, Math.max(limits.min, at));
    assert.ok(Math.abs(to - within) <= perPixel, `${to} for ${at}`);
  }
});

test('a step ends its size away in its direction, and there is none without a size or a place to start from', () => {
  assert.deepEqual([step(100, '5', 1), step(100, '5', -1), step(100, '-5', 1), step(0, '0.5', -1)].map((made) => made.position), [105, 95, 105, -0.5]);
  for (const [from, size] of [[100, ''], [100, '0'], [100, 'x'], [100, '1e999'], [null, '5']]) {
    const made = step(from, size, 1);
    assert.ok(made.why && made.position === undefined, `${from} and ${size}`);
  }
});

test('a group is sent in the order it was collected: a speed set before a move holds for that move', () => {
  const [speed, move] = [messages.setTo(SPEED, 50), messages.moveTo(AXIS, 300)];
  const slowerBack = [messages.setTo(SPEED, 10), messages.moveTo(AXIS, 0)];
  assert.deepEqual(messages.together([collected(speed), collected(move), collected(...slowerBack)]), [speed, move, ...slowerBack]);
});

test('a stop waits for no group, and nothing is collected unless a group is', () => {
  const [stop, move] = [messages.tell(AXIS, 'stop'), messages.moveTo(AXIS, 1)];
  const table = [[[move], null, false], [[move], [], true], [[stop], null, false], [[stop], [], false], [[stop], [collected(move)], false], [[move, stop], [], false]];
  for (const [commands, group, isCollected] of table) assert.equal(messages.isCollected(commands, group), isCollected);
});

test('a group stays collected, ahead of what came after it, until it is applied', () => {
  const [first, second, later] = [1, 2, 3].map((position) => collected(messages.moveTo(AXIS, position)));
  for (const outcome of ['rejected', 'not_queued', 'failed']) {
    assert.deepEqual(messages.leftToSend([first, second], [later], outcome), [first, second, later]);
    assert.deepEqual(messages.leftToSend([first], null, outcome), [first]);
  }
  assert.deepEqual(messages.leftToSend([first], [later], 'applied'), [later]);
  for (const none of [[], null]) assert.equal(messages.leftToSend([first], none, 'applied'), null);
});

test('an outcome says whether the commands were applied, and of a rejection which one it is for and by which block', () => {
  const commands = [messages.setTo(SPEED, 1), messages.moveTo(AXIS, 2)];
  const rejection = { explanation: 'no', command: 0, refused: { function_block: 'Guard', why: 'no' } };
  const applied = messages.outcomeOf({ period: '9' }, commands);
  assert.deepEqual([applied.outcome, applied.period], ['applied', 9]);
  const rejected = messages.outcomeOf({ period: '0', rejection }, commands);
  assert.deepEqual([rejected.outcome, rejected.function_block, rejected.rejected_target, rejected.why], ['rejected', 'Guard', SPEED.name, 'no']);
  const full = messages.outcomeOf({ rejection: { explanation: 'full', reason: 'REASON_QUEUE_FULL' } }, commands);
  assert.deepEqual([full.outcome, full.rejected_target, full.function_block], ['not_queued', null, null]);
  assert.equal(messages.outcomeOf({ period: '9', rejection }, commands.slice(0, 1)).rejected_target, null);
});

test('a value is read as its kind has it, and one that is none as none', () => {
  const value = (is) => messages.readingOf({ target: 'A', reading: is && { value: is }, period: '3' }).value;
  const table = [
    [{ boolean: false }, { boolean: false }], [{ axis: 'AXIS_STATE_NOT_HOMED' }, { axis: 'not_homed' }], [{ axis: 4711 }, { axis: 'unspecified' }],
    [{ float: { value: 0 } }, { float: 0 }], [{ float: {} }, { float: null }], [{ float: { value: 'NaN' } }, { float: null }],
    [{}, null], [undefined, null],
  ];
  for (const [is, read] of table) assert.deepEqual(value(is), read);
});

test('a reading no exchange carried is told apart from one of the first cycle', () => {
  const freshAt = (reading) => messages.readingOf({ target: 'A', reading, period: '3' }).fresh_at;
  assert.deepEqual([freshAt({ fresh_at: '0' }), freshAt({}), freshAt(undefined)], [0, null, null]);
});

test('an element of the drawing has its level or state to be coloured by, and a text says every value but a level', () => {
  const table = [
    [LAMP, { boolean: true }, {}, { level: 'on' }], [LAMP, { boolean: false }, {}, { level: 'off' }], [LAMP, null, {}, { level: 'unknown' }],
    [LAMP, { boolean: true }, { isCondition: true }, { level: 'raised' }],
    [AXIS, { axis: 'not_homed' }, {}, { state: 'not_homed', text: 'said' }], [AXIS, null, {}, { state: 'unknown', text: 'said' }],
    [COUNT, { integer: '4' }, { isState: true, meaning: 'run' }, { state: 'run', text: 'said' }],
    [COUNT, { integer: '4' }, { isState: true }, { state: 'unknown', text: 'said' }], [LEVEL, { float: 1 }, {}, { text: 'said' }],
  ];
  for (const [target, value, is, drawn] of table) assert.deepEqual(sent(messages.drawnAs(target, value, 'said', is)), drawn);
});

test('a reading from before the one the page has does not replace it', () => {
  const table = [[5, undefined, false], [5, { period: 4 }, false], [5, { period: 5 }, false], [5, { period: 6 }, true]];
  for (const [period, kept, isOlder] of table) assert.equal(messages.isOlder({ period }, kept), isOlder);
});

test('the messages of a stream come out whole wherever its pieces are cut', () => {
  const told = [{ target: 'A' }, { target: 'B\n' }, { target: 'ü' }];
  const text = told.map((one) => `${JSON.stringify(one)}\n`).join('');
  for (let size = 1; size <= text.length; size += 1) {
    const take = messages.messagesByLine();
    const pieces = Array.from({ length: Math.ceil(text.length / size) }, (_, at) => text.slice(at * size, (at + 1) * size));
    assert.deepEqual(pieces.flatMap(take), told);
  }
});

test('a part is folded under its whole at every depth, and what has no whole or is its own stands by itself', () => {
  const partOf = { Lift: undefined, 'Lift.Left': 'Lift', 'Lift.Left.position': 'Lift.Left', 'Lift.Right': 'Lift', Alone: 'Missing', A: 'B', B: 'A', C: 'C', 'A.part': 'A' };
  const targets = messages.targetsOf(Object.entries(partOf).map(([name, part_of]) => described(name, { part_of })));
  const folded = [...targets.values()].map((target) => [target.name, target.whole?.name ?? null, target.parts.map((part) => part.name)]);
  assert.deepEqual(folded, [
    ['Lift', null, ['Lift.Left', 'Lift.Right']], ['Lift.Left', 'Lift', ['Lift.Left.position']], ['Lift.Left.position', 'Lift.Left', []], ['Lift.Right', 'Lift', []],
    ['Alone', null, []], ['A', null, ['A.part']], ['B', null, []], ['C', null, []], ['A.part', 'A', []],
  ]);
});

test('a target is described with its kind, its features and its limits by the names the page goes by', () => {
  const [axis] = messages.targetsOf([described('Sled', {
    kind: 'KIND_AXIS', device: 0, features: ['AXIS_FEATURE_RELATIVE_POSITIONING'],
    limits: [{ quantity: 'QUANTITY_POSITION', min: 0, max: 600 }, { quantity: 'QUANTITY_SPEED', max: 5 }],
  })]).values();
  assert.deepEqual([axis.kind, axis.device, axis.features], ['axis', 0, ['relative_positioning']]);
  assert.deepEqual(axis.limits, { position: { min: 0, max: 600 }, speed: { min: null, max: 5 } });
});

test('the page has a view for the drawing and one for the objects only where there is one, and opens on the drawing', () => {
  const machine = (schematic, object_access, welcome = {}) => messages.machineOf({ schematic }, { period_us: '2000', devices: [], object_access }, welcome);
  assert.deepEqual(machine(true, false).views, ['schematic', 'targets', 'ring']);
  assert.deepEqual(machine(false, true).views, ['targets', 'ring', 'objects']);
});

test('the page commands only a server that says it may', () => {
  const may = (welcome) => messages.machineOf({}, { period_us: '1', devices: [] }, welcome).may_command;
  assert.deepEqual([{ may_command: true }, { may_command: false }, { outcome: 'failed' }].map(may), [true, false, false]);
});

test('the bytes of an object come back as they were sent', () => {
  const bytes = Array.from({ length: 256 }, (_, byte) => byte);
  assert.deepEqual(messages.deviceAnswerOf({ data: messages.bytesAsText(bytes) }), { outcome: 'done', data: bytes });
  assert.deepEqual(messages.deviceAnswerOf({ data: '' }), { outcome: 'done', data: [] });
  assert.equal(messages.deviceAnswerOf({ abort: 0x06090011 }).outcome, 'aborted');
  assert.equal(messages.deviceAnswerOf({ failure: 'gone' }).outcome, 'failed');
});

test('bytes are written only as they were typed: a text with anything that is no byte gives none', () => {
  const table = [
    ['01 0F', [1, 15]], [' ff,0x10 ', [255, 16]], ['7', [7]],
    ['', null], [' ', null], ['1G', null], ['01 0G', null], ['100', null], ['-1', null], ['0x', null],
  ];
  for (const [text, bytes] of table) assert.deepEqual(messages.bytesTyped(text), bytes, text);
});
