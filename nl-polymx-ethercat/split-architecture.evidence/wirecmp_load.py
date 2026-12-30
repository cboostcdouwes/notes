import collections
def load(f):
    d=collections.OrderedDict()
    for l in open(f):
        q,p,o,s,n=l.rstrip('\n').split('\t'); d.setdefault(q,[]).append((o,s,n))
    return d
