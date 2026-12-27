"""Draws assets/icon.ico: a snowy night seen through a rounded window."""
import math, os, random
from PIL import Image, ImageDraw, ImageFilter
S = 1024; random.seed(4)
def tile(a, n=5):
    return [(512 + a*math.copysign(abs(math.cos(t))**(2/n), math.cos(t)), 512 + a*math.copysign(abs(math.sin(t))**(2/n), math.sin(t))) for t in (math.radians(i/2) for i in range(720))]
m = Image.new("L", (S, S)); ImageDraw.Draw(m).polygon(tile(490), fill=255)
g = Image.new("RGB", (1, 3)); g.putdata([(18, 26, 74), (66, 66, 150), (226, 140, 150)])
art = g.resize((S, S), Image.BICUBIC).convert("RGBA")
def glow(box, col, blur):
    l = Image.new("RGBA", (S, S), col[:3] + (0,)); ImageDraw.Draw(l).ellipse(box, fill=col); return l.filter(ImageFilter.GaussianBlur(blur))
art.alpha_composite(glow((560, 110, 880, 430), (255, 240, 210, 120), 60))
d = ImageDraw.Draw(art); d.ellipse((620, 170, 820, 370), fill=(255, 246, 224))
d.polygon([(0, 720), (250, 400), (420, 600), (610, 430), (1024, 760), (1024, 1024), (0, 1024)], fill=(70, 72, 140))
d.polygon([(250, 400), (330, 494), (285, 520), (250, 490), (205, 530), (170, 502)], fill=(236, 240, 255))
d.polygon([(610, 430), (700, 502), (650, 530), (612, 500), (570, 520), (540, 494)], fill=(236, 240, 255))
def pine(x, base, h):
    for i in range(3):
        t = base - h + i*h*0.26; w = h*(0.20 + 0.09*i)
        d.polygon([(x, t), (x - w, t + h*0.44), (x + w, t + h*0.44)], fill=(24, 34, 74))
        d.polygon([(x, t), (x - w*.5, t + h*0.22), (x, t + h*.17), (x + w*.5, t + h*0.22)], fill=(236, 242, 255))
d.ellipse((-300, 740, 1000, 1500), fill=(214, 224, 250)); d.ellipse((300, 780, 1500, 1500), fill=(236, 242, 255))
pine(250, 850, 330); pine(420, 880, 230)
for x, y, r in [(150,200,17),(330,150,12),(470,270,20),(200,360,13),(900,470,18),(520,100,13),(760,560,15),(400,420,14),(880,640,13),(640,650,18),(90,560,15)]:
    d.ellipse((x-r, y-r, x+r, y+r), fill=(255, 255, 255))
img = Image.new("RGBA", (S, S)); img.paste(art, (0, 0), m)
o = img.resize((256, 256), Image.LANCZOS); here = os.path.dirname(os.path.abspath(__file__))
o.save(os.path.join(here, "icon.png")); o.save(os.path.join(here, "icon.ico"), sizes=[(s, s) for s in (16,20,24,32,48,64,256)])
