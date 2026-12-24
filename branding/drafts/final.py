"""Writes the chosen Yepbar SVGs into branding/. Run: python final.py"""
from build import *
O=OUT.parent;k='yep-bar'
def w(n,s): (O/n).write_text(s)
w('yepbar-app.svg',app(k).replace('translate(48 48)','translate(48 57)'))
w('yepbar-tray-dark-taskbar.svg',tray(k,16,W)); w('yepbar-tray-light-taskbar.svg',tray(k,16,D)); w('yepbar-menubar-template.svg',tray(k,16,'#000000'))
b=O/'badges';b.mkdir(exist_ok=True)
marks=[(f'waiting-{i}',str(i),C['waiting']) for i in range(1,10)]+[('waiting-9plus','9+',C['waiting'])]+[(s,g,C[s]) for s,g in ST[1:]]
for px in(16,32):
    for n_,g,c in marks:
        (b/f'{n_}-{px}-dark-taskbar.svg').write_text(tray(k,px,W,g,c,D))
        (b/f'{n_}-{px}-light-taskbar.svg').write_text(tray(k,px,D,g,D,c))
        (b/f'{n_}-{px}-menubar-template.svg').write_text(tray(k,px,'#000000',g))
