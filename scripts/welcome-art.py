# Draws the welcome note's own art: python3 scripts/welcome-art.py public/welcome/assets (needs rsvg-convert and Pillow)
import math,subprocess,sys,os,io
from PIL import Image
out=sys.argv[1]
INK="#1d2440"; CREAM="#fbf1e2"; RED="#c9302c"; GOLD="#eeb04e"
def render(svg,w):
    p=subprocess.run(["rsvg-convert","-w",str(w)],input=svg.encode(),capture_output=True,check=True).stdout
    return Image.open(io.BytesIO(p)).convert("RGB")
def wave(y,amp,length,phase,w,h,fill):
    pts=[f"M0 {h}"]+[f"L{x} {y+amp*math.sin(2*math.pi*(x/length)+phase)+amp*.28*math.sin(4*math.pi*(x/length)+phase*2+1):.1f}" for x in range(0,w+8,8)]+[f"L{w} {h}Z"]
    return f'<path d="{"".join(pts)}" fill="{fill}"/>'
def boat(x,y,s,tilt=0):
    # A folded paper boat: a sail peak between two hull points; three facets of one sheet.
    return f'''<g transform="translate({x:.1f} {y:.1f}) rotate({tilt:.2f}) scale({s})">
<path d="M0 -150 L-62 -32 L0 -8Z" fill="#fffaf1"/><path d="M0 -150 L62 -32 L0 -8Z" fill="#ead9c3"/>
<path d="M-150 -62 L-62 -32 L0 -8 L-10 40 L-92 40Z" fill="{CREAM}"/><path d="M150 -62 L62 -32 L0 -8 L-10 40 L92 40Z" fill="#dcc6ab"/>
<path d="M-62 -32 L0 -8 L62 -32 L0 -44Z" fill="#c9ae90"/>
<path d="M-38 -58 L-14 -96 M-33 -46 L-9 -84" stroke="{RED}" stroke-width="5" stroke-linecap="round"/></g>'''
def crane(x,y,s,c):
    return f'<g transform="translate({x} {y}) scale({s})"><path d="M0 0 L-46 -26 L-12 6Z" fill="{c}"/><path d="M0 0 L34 -40 L10 8Z" fill="{c}" opacity=".78"/><path d="M-12 6 L10 8 L48 2 L6 18Z" fill="{c}" opacity=".9"/></g>'
def stars(pts,links,c):
    s="".join(f'<path d="M{pts[a][0]} {pts[a][1]}L{pts[b][0]} {pts[b][1]}" stroke="{c}" stroke-width="2" stroke-opacity=".5"/>' for a,b in links)
    return s+"".join(f'<path d="M{x} {y-r} L{x+r*.28} {y-r*.28} L{x+r} {y} L{x+r*.28} {y+r*.28} L{x} {y+r} L{x-r*.28} {y+r*.28} L{x-r} {y} L{x-r*.28} {y-r*.28}Z" fill="{c}"/>' for x,y,r in pts)
def sky(w,h,cx,cy,rings,base):
    return f'<rect width="{w}" height="{h}" fill="{base}"/>'+"".join(f'<circle cx="{cx}" cy="{cy}" r="{r}" fill="{c}"/>' for r,c in rings)
SKY=[(980,"#2a2f55"),(800,"#443a66"),(640,"#74466d"),(490,"#b0566a"),(360,"#e07f62"),(250,"#f3ab6b")]
def hero():
    w,h=1600,860; cx,cy=1040,520
    # The constellation is an integral sign.
    I=[(300,86,13),(256,60,9),(214,92,15),(206,170,9),(214,262,12),(222,352,9),(212,430,14),(170,462,9),(126,436,12)]
    g=stars(I,[(i,i+1) for i in range(8)],"#fdf0d5")+stars([(420,150,8),(560,90,11),(70,250,8),(660,220,7),(480,300,6),(1480,90,10),(1330,60,7),(1540,240,7),(60,90,7)],[],"#fdf0d5")
    sun=f'<circle cx="{cx}" cy="{cy}" r="168" fill="{RED}"/><g fill="#f3ab6b">'+"".join(f'<rect x="{cx-180}" y="{cy+y}" width="360" height="{t}"/>' for y,t in ((26,7),(58,11),(94,15)))+'</g>'
    sea=wave(612,13,520,.4,w,h,"#8c3f5b")+wave(650,17,430,2.0,w,h,"#5b3560")
    front=wave(724,20,560,1.0,w,h,"#363058")+wave(786,20,470,3.1,w,h,INK)
    glint="".join(f'<rect x="{cx-a/2}" y="{y}" width="{a}" height="6" rx="3" fill="{GOLD}" opacity=".85"/>' for y,a in ((632,210),(654,130),(676,170),(700,84)))
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">{sky(w,h,cx,cy,SKY,INK)}{g}{sun}{crane(1270,220,1.25,CREAM)}{crane(1385,290,.85,CREAM)}{crane(1190,320,.62,CREAM)}{sea}{glint}{boat(620,688,1.45,-4)}{front}</svg>'
def frame(t):
    w,h=640,300; p=2*math.pi*t; cx,cy=430,150
    rings=[(r*.42,c) for r,c in SKY]
    tw=lambda k:4+3*math.sin(p+k)
    s=stars([(70,50,tw(0)),(150,96,tw(2)),(214,36,tw(4)),(590,44,tw(1)),(30,130,tw(3)),(300,60,tw(5))],[],"#fdf0d5")
    sun=f'<circle cx="{cx}" cy="{cy}" r="66" fill="{RED}"/>'
    bx=240; by=214+7*math.sin(p); tilt=7*math.cos(p)
    # Every wave moves a whole number of its lengths per loop, so the end meets the start.
    back=wave(200,6,213.3,-p+.5,w,h,"#8c3f5b")+wave(214,7,160,-p+2,w,h,"#5b3560")
    front=wave(234,8,213.3,-2*p+1,w,h,"#363058")+wave(262,8,160,-2*p+3,w,h,INK)
    cr=crane(500+10*math.sin(p),70+5*math.cos(p),.62,CREAM)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}">{sky(w,h,cx,cy,rings,INK)}{s}{sun}{cr}{back}{boat(bx,by,.62,tilt)}{front}</svg>'
render(hero(),1600).quantize(96,method=Image.Quantize.MEDIANCUT,dither=0).save(f"{out}/welcome-paper-boat.png",optimize=True)
N=24; fr=[render(frame(i/N),640) for i in range(N)]
pal=fr[0].quantize(48,dither=0)
fr=[f.quantize(palette=pal,dither=0) for f in fr]
fr[0].save(f"{out}/welcome-sailing.gif",save_all=True,append_images=fr[1:],duration=80,loop=0,optimize=True,disposal=1)
# Line drawings: page-coloured paper, so each theme can recolour them.
def drawing(w,h,body): return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}" font-family="sans-serif">{body}</svg>\n'
P='fill="#fffdf8" stroke="#26324f" stroke-width="2.5" stroke-linejoin="round"'
S='fill="#f3dfc6" stroke="#26324f" stroke-width="2.5" stroke-linejoin="round"'
CR='fill="none" stroke="#26324f" stroke-width="2" stroke-dasharray="7 6"'
A='fill="none" stroke="#c42424" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"'
def arrow(x1,y1,cx,cy,x2,y2):
    a=math.atan2(y2-cy,x2-cx); h=11
    q=lambda d:(x2-h*math.cos(a+d),y2-h*math.sin(a+d))
    (ax,ay),(bx,by)=q(.5),q(-.5)
    return f'<path d="M{x1} {y1}Q{cx} {cy} {x2} {y2}" {A}/><path d="M{ax:.1f} {ay:.1f}L{x2} {y2}L{bx:.1f} {by:.1f}" {A}/>'
steps={
"fold-1":f'<path d="M150 20H330V240H150Z" {P}/><path d="M150 130H330" {CR}/>'+arrow(352,44,410,130,352,216),
"fold-2":f'<path d="M130 60H350V210H130Z" {P}/><path d="M130 60L240 60L240 170Z" fill="none"/><path d="M240 60L130 170M240 60L350 170" {CR}/>'+arrow(140,40,190,20,226,96)+arrow(340,40,290,20,254,96),
"fold-3":f'<path d="M240 40L350 150H130Z" {S}/><path d="M240 40V150" stroke="#26324f" stroke-width="2.5"/><path d="M130 150H350V205H130Z" {P}/><path d="M130 178H350" {CR}/>'+arrow(376,206,410,160,372,112)+arrow(104,206,70,160,108,112),
"fold-4":f'<path d="M240 24L346 130L240 236L134 130Z" {P}/><path d="M240 24L346 130H134Z" {S}/><path d="M176 172H304" {CR}/>'+arrow(240,252,330,236,262,150),
"fold-5":f'<path d="M240 40L302 156L240 180L178 156Z" {S}/><path d="M240 40V180" stroke="#26324f" stroke-width="2.5"/><path d="M90 126L178 156L240 180L302 156L390 126L332 228H148Z" {P}/><path d="M240 180L230 228" stroke="#26324f" stroke-width="2.5"/>'+arrow(76,150,50,140,40,112)+arrow(404,150,430,140,440,112),
}
for n,b in steps.items(): open(f"{out}/welcome-{n}.svg","w").write(drawing(480,264,b))
def label(x,y,title,sub,anchor): 
    return f'<text x="{x}" y="{y}" text-anchor="{anchor}" font-size="29" font-weight="700" fill="#26324f">{title}</text><text x="{x}" y="{y+27}" text-anchor="{anchor}" font-size="22" fill="#4a546a">{sub}</text>'
L='fill="none" stroke="#c42424" stroke-width="2.2"'
dot=lambda x,y:f'<circle cx="{x}" cy="{y}" r="4.5" fill="#c42424"/>'
sea="".join(f'<path d="M{x0} {y}'+"".join(f'q14 -9 28 0t28 0' for _ in range(n))+f'" fill="none" stroke="#2f7f95" stroke-width="2.5" stroke-linecap="round"/>' for x0,y,n in ((130,292,8),(178,312,6),(240,331,4)))
b=f'''<path d="M350 50L430 196L350 226L270 196Z" {S}/><path d="M350 50V226" stroke="#26324f" stroke-width="2.5"/>
<path d="M160 158L270 196L350 226L430 196L540 158L466 284H234Z" {P}/><path d="M350 226L338 284" stroke="#26324f" stroke-width="2.5"/>{sea}
<path d="M366 104L440 62H474" {L}/>{dot(366,104)}{label(482,60,"Read","Sit back.","start")}
<path d="M236 222L222 104H206" {L}/>{dot(236,222)}{label(198,96,"Live","Write here.","end")}
<path d="M462 236L540 244H550" {L}/>{dot(462,236)}{label(558,240,"Source","Every plank.","start")}
'''
open(f"{out}/welcome-boat-anatomy.svg","w").write(drawing(700,350,b))
