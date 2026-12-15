"""Share-link size experiment (M27): shares identical Notes/Beats/Voices/Bars/Rhythms of a
GuitarScore-written score.gpif by id, then measures LZMA2. Run in a folder of .gp files
written by `gscore-cli convert` (named s1.gp, s2.gp, ...). See docs/milestones/m27-handoff-share-link.md."""
import zipfile, lzma, glob, re, sys, xml.etree.ElementTree as ET
from compression import zstd
def X(b): return len(lzma.compress(b, format=lzma.FORMAT_RAW, filters=[{"id":lzma.FILTER_LZMA2,"preset":9|lzma.PRESET_EXTREME,"lc":4,"lp":0,"pb":0}]))
def dedupe(root):
    # bottom-up: the referenced id lists are space separated in <Notes>, <Beats>, <Voices>, <Bars>; Rhythm by ref
    plan=[('Rhythms','Rhythm',None),('Notes','Note',None),('Beats','Beat',None),('Voices','Voice',None),('Bars','Bar',None)]
    remaps={}
    for coll,tag,_ in plan:
        c=root.find(coll)
        if c is None: continue
        # apply child remaps inside this collection first
        for el in c:
            if tag=='Beat':
                r=el.find('Rhythm')
                if r is not None: r.set('ref', remaps['Rhythm'].get(r.get('ref'),r.get('ref')))
                n=el.find('Notes')
                if n is not None and n.text: n.text=' '.join(remaps['Note'].get(i,i) for i in n.text.split())
            if tag=='Voice':
                b=el.find('Beats')
                if b is not None and b.text: b.text=' '.join(remaps['Beat'].get(i,i) for i in b.text.split())
            if tag=='Bar':
                v=el.find('Voices')
                if v is not None and v.text: v.text=' '.join(remaps['Voice'].get(i,i) if i!='-1' else i for i in v.text.split())
        seen={}; remap={}
        for el in list(c):
            i=el.get('id'); del el.attrib['id']
            k=ET.tostring(el); el.set('id',i)
            if k in seen: remap[i]=seen[k]; c.remove(el)
            else: seen[k]=i
        remaps[tag]=remap
    mb=root.find('MasterBars')
    for m in mb:
        b=m.find('Bars')
        if b is not None and b.text: b.text=' '.join(remaps['Bar'].get(i,i) for i in b.text.split())
    return root
tot=[]
for p in sorted(glob.glob('s*.gp'), key=lambda p:int(p[1:-3])):
    g=zipfile.ZipFile(p).read('Content/score.gpif')
    m=re.sub(rb'>\s+<', b'><', g)
    root=dedupe(ET.fromstring(m))
    d=ET.tostring(root)
    a=X(g); b=X(d)
    tot.append((p,a,b))
    print(f"{p:8} xz {a:>7}  shared {b:>7}  link chars ~{(b*4+2)//3:>7}")
