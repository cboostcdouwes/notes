"""The third machine test, step by step: python3 steps.py <step>. Sled in mm, lights in um."""
import os, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
SIM = 'SIM' in os.environ
m, SLED, LIFT, AXES = Machine(), 'Sled', 'LightLift', ('Light1', 'Light2', 'Sled')
if SIM: m.closed = lambda: m.value('SafetyEthercatSafe')
def number(name): return round(m.value(name) or 0, 2)
def where(): return ' | '.join(f"{a} {m.state(a)} {number(a + '.position')} at {number(a + '.speed')}/s" for a in AXES)
def ready():
    if SIM: m.give(('SledFlipperProtection.bypass', {'digital': True}))
    if not (m.closed() and m.value('Supervision.alive')): sys.exit('not ready: circuit closed %s, alive %s' % (m.closed(), m.value('Supervision.alive')))
    if not SIM and not (m.value('FlipperAtUp') and not m.value('FlipperDown')): sys.exit('the flipper is not up')
def must(done, what):
    if not done: say('!! ends here:', what, where()); sys.exit(1)
def speed(axis, value): must(m.give((axis + '.move_speed', {'decimal': value})).get('outcome') == 'applied', f'{axis} speed')
def powered(axis):
    if m.state(axis) == 'error': m.axis(axis, 'reset_fault'); time.sleep(.7)
    if m.state(axis) == 'disabled': m.axis(axis, 'enable'); m.wait(axis, ['not_homed', 'idle'], 10)
    must(m.state(axis) in ('not_homed', 'idle'), axis + ' has no power')
def homed(axis):
    began = time.time(); must(m.axis(axis, 'home'), 'home refused'); time.sleep(.2)
    must(m.wait(axis, ['idle'], 90), 'homing'); say(axis, 'homed in', round(time.time() - began, 1), 's:', where())
def go(axis, to, within=60):
    began = time.time(); must(m.axis(axis, {'move_to': {'position': to}}), 'move refused'); must(m.ends(axis, within), 'move'); say('there in', round(time.time() - began, 1), 's:', where())
def stop_in(axis, to, after, command='stop'):
    must(m.axis(axis, {'move_to': {'position': to}}), 'move refused'); time.sleep(after); say('moving:', where())
    of = 'Light1' if axis == LIFT else axis
    at, began = number(of + '.position'), time.time(); m.axis(axis, command); time.sleep(.05)
    while time.time() - began < 6 and abs(number(of + '.speed')) > .5: time.sleep(.01)
    say(command, 'took', round(time.time() - began, 2), 's and', round(number(of + '.position') - at, 2)); time.sleep(1); say('a second later:', where())

def lights_slow():
    """1: the lights at 1 mm/s."""
    ready(); powered(LIFT); say(where())
    for light in ('Light1', 'Light2'): speed(light, 1000)
    homed(LIFT); go(LIFT, 3000); stop_in(LIFT, 8000, 2); go(LIFT, 1000)
def lights():
    """1: the lights at their full speed, with a stop upwards and one downwards, and three homings."""
    ready(); powered(LIFT)
    for light in ('Light1', 'Light2'): speed(light, 5000)
    stop_in(LIFT, 40000, 3); stop_in(LIFT, 0, 1.5); go(LIFT, 40000)
    for _ in range(3): homed(LIFT); go(LIFT, 3000)
def sled_slow():
    """1: the sled at 50 mm/s."""
    ready(); powered(SLED); say(where()); speed(SLED, 50); homed(SLED); go(SLED, 5); go(SLED, 100); stop_in(SLED, 300, 1.5); stop_in(SLED, 400, 1.5, 'hold')
    must(m.value('Sled.held'), 'not held'); m.axis(SLED, 'resume'); time.sleep(.5); must(m.ends(SLED, 20), 'resumed move'); say('resumed to', where()); go(SLED, 5)
def sled():
    """1: the sled at 500 mm/s: stop, hold and resume, a hold ended by a stop, replaced moves, a move with two speed changes."""
    ready(); must(m.state(SLED) == 'idle', 'the sled is not homed'); speed(SLED, 500); m.give(('Sled.move_acceleration', {'decimal': 1000}))
    go(SLED, 5); stop_in(SLED, 1206, .9); stop_in(SLED, 5, .7, 'hold'); m.axis(SLED, 'resume'); time.sleep(.3); must(m.ends(SLED, 20), 'resumed move'); say('resumed to', where())
    stop_in(SLED, 900, .8, 'hold'); m.axis(SLED, 'stop'); time.sleep(.3); must(m.state(SLED) == 'idle' and not m.value('Sled.held'), 'the stop does not end the hold')
    say('replaced moves'); m.axis(SLED, {'move_to': {'position': 5}}); time.sleep(.4); m.axis(SLED, {'move_to': {'position': 700}}); time.sleep(.5); go(SLED, 300)
    go(SLED, 5)
    for name, value in (('at_1', 300), ('speed_1', 100), ('at_2', 500), ('speed_2', 500)): m.give((f'SledProfile.{name}', {'decimal': value}))
    say('speed changes', m.give(('SledProfile.count', {'number': 2}), (SLED, {'axis_command': {'move_to': {'position': 1000}}})).get('outcome'))
    began = time.time(); time.sleep(.2)
    while m.state(SLED) == 'moving' and time.time() - began < 20: say(number('Sled.position'), number('Sled.speed'), 'failed', m.value('SledProfile.failed')); time.sleep(.25)
    go(SLED, 5)
def homings(seconds=120):
    """1: homing and a move to 5 mm, again and again."""
    ready(); must(m.state(SLED) == 'idle', 'the sled is not homed'); speed(SLED, 100); began, taken, stuck = time.time(), 0, 0
    while time.time() - began < seconds:
        must(m.axis(SLED, 'home'), 'home refused'); time.sleep(.1); must(m.wait(SLED, ['idle'], 40), 'homing')
        must(m.axis(SLED, {'move_to': {'position': 5}}), 'move refused'); time.sleep(.1)
        if m.wait(SLED, ['idle'], 6): taken += 1
        else: stuck += 1; say('not taken, round', taken + stuck)
    say('taken', taken, 'not taken', stuck)
def under_flipper():
    """2: the sled at 20 mm/s over its travel and back; each press of Start on the operator panel is a mark."""
    ready(); must(m.state(SLED) == 'idle', 'the sled is not homed'); speed(SLED, 200); go(SLED, 350); speed(SLED, 20)
    say('press Start when the carriage begins to be under the flipper, and again when it no longer is')
    for to in (1206, 350):
        must(m.axis(SLED, {'move_to': {'position': to}}), 'move refused'); time.sleep(.3); before = m.value('Start')
        while m.state(SLED) == 'moving':
            now = m.value('Start')
            if now and not before: say('MARK at', number('Sled.position'), 'mm, towards', to)
            before = now; time.sleep(.005)
    say('done', where())
def cut_moving():
    """3: the safety circuit opened by SafetyEthercatSafe while the sled and the lights move slowly."""
    ready(); must(m.state(SLED) == 'idle' and m.state(LIFT) == 'idle', 'not homed'); speed(SLED, 200); go(SLED, 300); speed(SLED, 100)
    for light in ('Light1', 'Light2'): speed(light, 2500)
    m.axis(LIFT, {'move_to': {'position': 40000}}); time.sleep(1); m.axis(SLED, {'move_to': {'position': 1000}}); time.sleep(2.5); say('moving:', where())
    at = {a: number(a + '.position') for a in AXES}; began = time.time(); say('SafetyEthercatSafe off', m.give(('SafetyEthercatSafe', {'digital': False})).get('outcome')); last = None
    while time.time() - began < 6:
        now = (m.closed(), m.value('Sled.safe_torque_off'), *(m.state(a) for a in AXES))
        if now != last: say(round(time.time() - began, 3), 'closed, torque off, states:', *now, '|', where()); last = now
        time.sleep(.004)
    say('stand', {a: round(number(a + '.position') - at[a], 2) for a in AXES}, 'further:', where())
def after_reset():
    """3: switches SafetyEthercatSafe on, waits for the safety reset, and sees that nothing moves by itself; then homes and moves."""
    m.give(('SafetyEthercatSafe', {'digital': True})); say('waits for the safety reset'); end = time.time() + 900
    before = {a: number(a + '.position') for a in AXES}
    while not m.closed() and time.time() < end: time.sleep(.02)
    must(m.closed(), 'no reset'); say('closed'); time.sleep(5)
    moved = {a: round(number(a + '.position') - before[a], 2) for a in AXES}; say('since before the reset', moved, where())
    ready(); powered(SLED); time.sleep(2); say('sled enabled:', where()); speed(SLED, 50)
    say('a move before homing:', m.give((SLED, {'axis_command': {'move_to': {'position': 500}}}))); time.sleep(1); say(where())
    if m.state(SLED) == 'moving': m.axis(SLED, 'stop'); must(m.wait(SLED, ['idle'], 5), 'stop')
    homed(SLED); go(SLED, 50); powered(LIFT); homed(LIFT); go(LIFT, 3000)
def kill():
    """5: the server killed while the sled moves at 100 mm/s, then started again."""
    ready(); must(m.state(SLED) == 'idle', 'the sled is not homed'); speed(SLED, 200); go(SLED, 300); speed(SLED, 100)
    m.axis(SLED, {'move_to': {'position': 1000}}); time.sleep(2); say('kills it at', where())
    subprocess.run(['docker', 'kill', 'polymx-split-server'], check=True); say('killed; last read', number('Sled.position')); time.sleep(8)
    subprocess.run(['docker', 'start', 'polymx-split-server'], check=True); time.sleep(12); say('after the start:', where(), 'closed', m.closed())
def watch(seconds=600):
    """6: what the server tells while a drive's supply is switched off and on."""
    names = ['bus.in_control', *(n for a in AXES for n in (a, a + '.not_answering', a + '.safe_torque_off', a + '.fault_code'))] + [n for n in m.now if n.endswith('.not_answering')]
    began, last = time.time(), {}
    while time.time() - began < seconds:
        for n in names:
            v = m.value(n)
            if last.get(n) != v: say(n, last.get(n), '->', v); last[n] = v
        time.sleep(.01)
if __name__ == '__main__':
    step = globals()[sys.argv[1]]; say('----', step.__doc__); step(*map(float, sys.argv[2:])); say('ready:', where())
