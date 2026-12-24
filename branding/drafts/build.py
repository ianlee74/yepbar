"""Builds the draft logo SVGs and compare.html. Run: python build.py"""
import pathlib
OUT=pathlib.Path(__file__).parent
G={ # 16x16 grid
'gate-bell':'<path fill-rule="evenodd" d="M2 11V7A6 6 0 0 1 14 7V11H15V13H1V11ZM6 11V8A2 2 0 0 1 10 8V11Z"/><path d="M6 14H10A2 2 0 0 1 6 14Z"/>',
'yep-bar':'<path d="M3 4.4L6 7.4L12 1.4" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/><rect x="1" y="11" width="14" height="3" rx="1.5"/>',
'knocker':'<circle cx="8" cy="3" r="2.5"/><path fill-rule="evenodd" d="M8 4A6 6 0 1 1 8 16A6 6 0 0 1 8 4ZM8 6A4 4 0 1 0 8 14A4 4 0 0 0 8 6Z"/>'}
T={'gate-bell':('A. Gate bell','A gateway arch that is also a bell. Made for Gatebell; also suits Knockbell.'),
'yep-bar':('B. Yep bar','A tick sitting on the taskbar. Made for Yepbar; works with any name.'),
'knocker':('C. Knocker','A door knocker: someone is waiting. Made for Knockbell; also suits Gatebell.')}
S={'1':'010 110 010 010 111','2':'110 001 010 100 111','3':'110 001 010 001 110','4':'101 101 111 001 001','5':'111 100 110 001 110','6':'011 100 111 101 111','7':'111 001 010 010 010','8':'111 101 111 101 111','9':'111 101 111 001 110','+':'000 010 111 010 000','?':'110 001 010 000 010','x':'000 101 010 101 000','>':'100 110 111 110 100','v':'00001 00010 10100 01000 00000'}
L={'1':'00100 01100 00100 00100 00100 00100 01110','2':'01110 10001 00001 00110 01000 10000 11111','3':'11110 00001 00001 01110 00001 00001 11110','4':'00010 00110 01010 10010 11111 00010 00010','5':'11111 10000 11110 00001 00001 10001 01110','6':'01110 10000 10000 11110 10001 10001 01110','7':'11111 00001 00010 00100 01000 01000 01000','8':'01110 10001 10001 01110 10001 10001 01110','9':'01110 10001 10001 01111 00001 00001 01110','+':'00000 00100 00100 11111 00100 00100 00000','?':'01110 10001 00001 00110 00100 00000 00100','x':'00000 10001 01010 00100 01010 10001 00000','>':'10000 11000 11100 11110 11100 11000 10000','v':'00000 00001 00010 10100 01000 00000 00000'}
def bits(txt,F,x,y,p):
    d=''
    for c in txt:
        rows=F[c].split()
        for j,r in enumerate(rows):
            for i,b in enumerate(r):
                if b=='1': d+=f'M{x+i*p:g} {y+j*p:g}h{p:g}v{p:g}h-{p:g}z'
        x+=(len(rows[0])+1)*p
    return d
n=0
def tray(k,px,ink,badge=None,fill=None,digit=None):
    """badge text; fill=badge colour; digit=None cuts the digits out (single-colour template icon)"""
    global n;n+=1;m=f'm{n}'
    if not badge: return f'<svg xmlns="http://www.w3.org/2000/svg" width="{px}" height="{px}" viewBox="0 0 16 16" color="{ink}" fill="{ink}">{G[k]}</svg>'
    if px<=16: F,p,cw,pad,h=S,1,sum(len(S[c].split()[0]) for c in badge)+len(badge)-1,1,7
    else: F,p,cw,pad,h=L,.5,(6*len(badge)-1)*.5,1,5.5
    w=max(cw+2*pad,h); x=16-w; y=16-h; r=2 if px<=16 else 1.75
    d=bits(badge,F,x+(w-cw)/2,y+1,p)
    hole='' if digit else f'<path d="{d}" fill="#000"/>'
    top=f'<path d="{d}" fill="{digit}"/>' if digit else ''
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{px}" height="{px}" viewBox="0 0 16 16" color="{ink}" fill="{ink}"><defs>'
     f'<mask id="{m}a" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16"><rect width="16" height="16" fill="#fff"/><rect x="{x-1:g}" y="{y-1:g}" width="{w+2:g}" height="{h+2:g}" rx="{r+1}" fill="#000"/></mask>'
     f'<mask id="{m}b" maskUnits="userSpaceOnUse" x="0" y="0" width="16" height="16"><rect width="16" height="16" fill="#fff"/>{hole}</mask></defs>'
     f'<g mask="url(#{m}a)">{G[k]}</g><rect x="{x:g}" y="{y:g}" width="{w:g}" height="{h:g}" rx="{r}" fill="{fill or ink}" mask="url(#{m}b)"/>{top}</svg>')
def app(k,px=256):
    return f'<svg xmlns="http://www.w3.org/2000/svg" width="{px}" height="{px}" viewBox="0 0 256 256"><rect x="8" y="8" width="240" height="240" rx="54" fill="#1d2233"/><g transform="translate(48 48) scale(10)" color="#ffb21f" fill="#ffb21f">{G[k]}</g></svg>'
ZOOM='''<h2 style="margin-top:28px">16 px icons, true pixels enlarged 5x</h2><div id="z"></div><script>
document.querySelectorAll('section').forEach(s=>{const b=s.querySelectorAll('.bar');[b[0],b[1],b[6]].forEach(r=>{const w=document.createElement('div');w.className=r.className;w.style.cssText='display:inline-flex;gap:14px;margin:0 6px 6px 0;padding:8px';
r.querySelectorAll('svg').forEach(v=>{const c=document.createElement('canvas');c.width=c.height=16;c.style.cssText='width:48px;height:48px;image-rendering:pixelated';w.append(c);const i=new Image;i.onload=()=>c.getContext('2d').drawImage(i,0,0,16,16);i.src='data:image/svg+xml,'+encodeURIComponent(v.outerHTML)});z.append(w)})})</script>'''.replace('5x','3x')
W,D='#ffffff','#1f2328'
C=dict(waiting='#ffb21f',running='#4cc6ff',stopped='#ff4040',done='#5fd38d',unknown='#8a8fa8')
ST=[('waiting','3'),('running','>'),('stopped','x'),('done','v'),('unknown','?')]
def lum(h):
    f=lambda v:v/12.92 if v<=.03928 else ((v+.055)/1.055)**2.4
    a,b,c=[f(int(h[i:i+2],16)/255) for i in(1,3,5)];return .2126*a+.7152*b+.0722*c
def cr(a,b):
    a,b=sorted((lum(a),lum(b)),reverse=True);return (a+.05)/(b+.05)
if __name__=='__main__':
    for s,c in C.items(): print(s,'on light bar %.1f | on dark bar %.1f | with dark ink %.1f'%(cr(c,'#f3f3f3'),cr(c,'#1c1c1c'),cr(c,D)))
    h=''
    for k in G:
        (OUT/f'{k}-tray.svg').write_text(tray(k,16,D)); (OUT/f'{k}-app.svg').write_text(app(k))
        def bar(cls,ink,f,px):
            cells=tray(k,px,ink)
            for b in('1','3','9','9+'):
                cells+=tray(k,px,ink,b,*f('#ffb21f'))
            return f'<div class="bar {cls}">{cells}</div>'
        def states(cls,ink,f): return f'<div class="bar {cls}">'+''.join(tray(k,16,ink,b,*f(C[s])) for s,b in ST)+'</div>'
        dk=lambda c:(c,D); lt=lambda c:(D,c); mono=lambda c:(None,None)
        h+=f'<section><h2>{T[k][0]}</h2><p>{T[k][1]}</p>{app(k)}<h3>16 px: none, 1, 3, 9, 9+</h3>{bar("d",W,dk,16)}{bar("l",D,lt,16)}<h3>32 px</h3>{bar("d",W,dk,32)}{bar("l",D,lt,32)}<h3>macOS menu bar, one colour</h3>{bar("l",D,mono,16)}{bar("d",W,mono,16)}<h3>Status: waiting, running, stopped, done, unknown</h3>{states("d",W,dk)}{states("l",D,lt)}</section>'
    (OUT/'compare.html').write_text('<!doctype html><meta charset="utf-8"><title>Logo concepts</title><style>body{font:14px Segoe UI,system-ui,sans-serif;margin:24px;background:#fff;color:#1f2328}main{display:grid;grid-template-columns:repeat(3,minmax(270px,1fr));gap:24px;max-width:1000px}h1{font-size:22px}h2{font-size:18px;margin:0}h3{font-size:12px;font-weight:600;margin:16px 0 6px}p{min-height:40px;margin:4px 0 12px}.bar{display:flex;gap:16px;align-items:center;padding:10px 14px;border:1px solid #d0d0d0}.d{background:#1c1c1c}.l{background:#f3f3f3}</style><h1>Logo concepts</h1><main>'+h+'</main>'+ZOOM,encoding='utf-8')
