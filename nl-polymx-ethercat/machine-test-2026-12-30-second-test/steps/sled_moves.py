"""Hold and resume, a move that replaces another, and a move with speed changes."""
import os, sys, time
sys.path.insert(0, os.path.dirname(__file__))
from machine import Machine, say
m = Machine()
to = lambda position: m.axis('Sled', {'move_to': {'position': position}})
where = lambda: (m.state('Sled'), m.value('Sled.held'), round(m.value('Sled.position') / 1000, 1), 'mm', round((m.value('Sled.speed') or 0) / 1000), 'mm/s')
assert m.closed() and m.state('Sled') == 'idle' and m.value('FlipperAtUp') and not m.value('FlipperDown'), 'not ready'
say(m.give(('Sled.move_speed', {'decimal': 500000}), ('Sled.move_acceleration', {'decimal': 1000000})))
to(5000); m.ends('Sled', 20)
say('-- hold and resume'); to(900000); time.sleep(.9); say(*where()); m.axis('Sled', 'hold'); time.sleep(1.5); a = m.value('Sled.position'); say('held', *where()); time.sleep(1); say('crept', m.value('Sled.position') - a, 'um')
m.axis('Sled', 'resume'); time.sleep(.3); say(*where()); m.ends('Sled', 20); say('ended', *where())
say('-- hold, then stop'); to(100000); time.sleep(.7); m.axis('Sled', 'hold'); time.sleep(1.5); say('held', *where()); m.axis('Sled', 'stop'); time.sleep(.3); say('after the stop', *where())
say('-- replaced moves'); to(5000); time.sleep(.6); to(700000); time.sleep(.5); to(300000); m.ends('Sled', 20); say('ended', *where())
say('-- stop'); to(1206000); time.sleep(.8); say(*where()); m.axis('Sled', 'stop'); time.sleep(1.2); say('stands', *where())
say('-- speed changes'); to(5000); m.ends('Sled', 20)
for name, value in (('at_1', 300000), ('speed_1', 100000), ('at_2', 500000), ('speed_2', 500000)): m.give((f'SledProfile.{name}', {'decimal': value}))
say(m.give(('SledProfile.count', {'number': 2}), ('Sled', {'axis_command': {'move_to': {'position': 1000000}}})))
start = time.time()
while time.time() - start < 20:
    time.sleep(.2); say(*where(), 'changes', m.value('SledProfile.count'), 'failed', m.value('SledProfile.failed'))
    if m.state('Sled') != 'moving': break
say('speed setting after it', m.value('Sled.move_speed')); to(5000); m.ends('Sled', 20); say('end', *where())
