"""Aligns the distinct images of the verified driver and another one: order, and how far each change is shifted."""
import sys
from wirecmp_load import load
from difflib import SequenceMatcher
v=sys.argv[1]
for d in('ix7nh','ecomodul'):
    a,b=load(f'wire-out/old/{d}'),load(f'wire-out/{v}/{d}'); print('##',d)
    def runs(x):
        r=[]
        for i,(o,*_) in enumerate(x):
            if not r or r[-1][1]!=o: r.append((i,o))
        return r
    for q in a:
        x,y=runs(a[q]),runs(b[q]); m=SequenceMatcher(None,[o for _,o in x],[o for _,o in y],autojunk=False)
        shifts=set(); extra=[]
        for t,i,j,k,l in m.get_opcodes():
            if t=='equal': shifts|={y[k+n][0]-x[i+n][0] for n in range(j-i)}
            else: extra.append((t,[(p,o[-50:]) for p,o in x[i:j]],[(p,o[-50:]) for p,o in y[k:l]]))
        print(f'{q:46}','same order' if not extra else 'DIFFERS','shift by',sorted(shifts)); [print('     ',e) for e in extra]
