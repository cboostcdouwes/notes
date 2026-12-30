"""The new server's panel on this PC, for the steps of the machine test."""
import http.client, json, os, threading, time, urllib.request

HOST, PORT = '127.0.0.1', int(os.environ.get('PANEL_PORT', 8081))

class Machine:
    def __init__(self):
        self.now, self.link = {}, http.client.HTTPConnection(HOST, PORT, timeout=5)
        threading.Thread(target=self._follow, daemon=True).start()
        time.sleep(1)

    def _follow(self):
        while True:
            try:
                for line in urllib.request.urlopen(f'http://{HOST}:{PORT}/api/readings?browser=424242', timeout=20):
                    if line.startswith(b'data:'):
                        told = json.loads(line[5:])
                        for one in told if isinstance(told, list) else []:
                            self.now[one['target']] = one.get('value')
            except Exception as error:
                print('readings:', error, flush=True); time.sleep(.5)

    def post(self, path, body):
        for again in (True, False):
            try:
                self.link.request('POST', path, json.dumps(body), {'content-type': 'application/json'})
                return json.loads(self.link.getresponse().read())
            except (http.client.HTTPException, OSError):
                self.link.close()
                if not again: raise

    def give(self, *commands):
        return self.post('/api/commands', {'commands': [{'target': t, 'value': v} for t, v in commands]})

    def axis(self, name, command):
        answer = self.give((name, {'axis_command': command}))
        say(name, json.dumps(command), answer.get('outcome'), '' if answer.get('outcome') == 'applied' else answer)
        return answer.get('outcome') == 'applied'

    def object(self, device, index, sub=0):
        data = self.post('/api/object/read', {'device': device, 'index': index, 'subindex': sub}).get('data')
        return None if data is None else int.from_bytes(bytes(data), 'little')

    def value(self, name):
        value = self.now.get(name)
        return None if value is None else next(iter(value.values()))

    def state(self, name): return self.value(name)

    def wait(self, name, states, within):
        end = time.time() + within
        while time.time() < end:
            if self.state(name) in states: return True
            if self.state(name) == 'error' and 'error' not in states: break
            time.sleep(.01)
        say('!', name, 'is', self.state(name), 'not', states); return False

    def ends(self, name, within):
        """The command just given: seen under way, then over."""
        began = time.time()
        while self.state(name) == 'idle' and time.time() - began < .6: time.sleep(.01)
        return self.wait(name, ['idle'], within)

    def closed(self): return self.value('EK1960-0000@9.stop') is False

def say(*words): print(time.strftime('%H:%M:%S', time.gmtime()) + f'.{int(time.time() * 1000) % 1000:03}', *words, flush=True)
