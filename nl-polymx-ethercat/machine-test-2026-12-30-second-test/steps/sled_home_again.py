"""Homes the sled and moves it to 5 mm, again and again, until a move is not taken or a minute is over."""
import os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from machine import Machine, say
m, S, DRIVE = Machine(), 'Sled', 11
assert m.closed() and m.value('FlipperAtUp') and m.value('Supervision.alive'), 'not ready'
def drive():
    read = {name: m.object(DRIVE, index) for name, index in dict(status=0x6041, control=0x6040, mode=0x6060, mode_shown=0x6061, target=0x607A).items()}
    say(m.state(S), *[f'{name}={value:#x}' if value is not None else f'{name}=?' for name, value in read.items()], 'at', m.value('Sled.position'), 'torque', m.value('Sled.torque'))
if m.state(S) == 'disabled':
    m.axis(S, 'enable')
    if not m.wait(S, ['not_homed', 'idle'], 5): sys.exit(1)
    drive()
m.give(('Sled.move_speed', {'decimal': 100000}))
began, taken = time.time(), 0
while time.time() - began < 58:
    if m.give((S, {'axis_command': 'home'})).get('outcome') != 'applied': say('home refused'); break
    time.sleep(.1)
    if not m.wait(S, ['idle'], 40): drive(); break
    if m.give((S, {'axis_command': {'move_to': {'position': 5000}}})).get('outcome') != 'applied': say('move refused'); drive(); break
    time.sleep(.1)
    if m.value('Sled.command_not_taken') or not m.wait(S, ['idle'], 6) or m.value('Sled.command_not_taken'):
        say('NOT TAKEN after', taken, 'good ones'); drive(); time.sleep(3); drive(); break
    taken += 1
say('taken', taken, 'in', round(time.time() - began), 's')
