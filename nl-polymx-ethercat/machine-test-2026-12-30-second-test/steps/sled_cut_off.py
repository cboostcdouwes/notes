"""Cuts a slow move of the sled off by its power stage, then enables, homes and moves it. Ends at a move that is not taken."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from machine import Machine, say
rounds, m = int(sys.argv[1]), Machine()
def word(): return 'status, control: ' + ' '.join(f'{m.object(11, index) or 0:#06x}' for index in (0x6041, 0x6040))
assert m.closed() and m.value('FlipperAtUp') and not m.value('FlipperDown'), 'not ready'
say(m.give(('Sled.move_speed', {'decimal': 100000}), ('Sled.move_acceleration', {'decimal': 1000000})))
for turn in range(rounds + 1):
    if not m.closed(): say('! the safety circuit opened'); break
    if m.state('Sled') == 'disabled' and not (m.axis('Sled', 'enable') and m.wait('Sled', ['not_homed', 'idle'], 10)): break
    time.sleep(.5 + turn % 3)
    at = m.value('Sled.position')
    if not (m.axis('Sled', 'home') and m.wait('Sled', ['homing'], 1) and m.wait('Sled', ['idle'], 60)): break
    time.sleep(.4); say('round', turn, 'homed, was at', at, word())
    m.axis('Sled', {'move_to': {'position': 5000}})
    if not m.ends('Sled', 6):
        time.sleep(3); say('!! not taken:', m.state('Sled'), m.value('Sled.command_not_taken'), m.value('Sled.position'), word()); sys.exit(3)
    if turn == rounds: say('done'); sys.exit(0)
    m.axis('Sled', {'move_to': {'position': 1206000}}); time.sleep(1.2 + .4 * (turn % 3))
    before = m.value('Sled.position'); m.axis('Sled', 'disable'); m.wait('Sled', ['disabled'], 5); time.sleep(1)
    say('cut off at', before, 'stands at', m.value('Sled.position'), word())
sys.exit(1)
