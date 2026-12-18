"""Static weights of Reze's variable fonts, for GPUI on Linux.

GPUI's Linux text system (cosmic-text) uses a variable font's default
instance only, so Manrope would draw at its 200 default weight. These
static instances (OFL, like their sources in smd-core/fonts) give every
weight the app asks for. Run from the repository root:

    python3 desktop/gpui/fonts/make_static.py
"""
from pathlib import Path

from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

SOURCES = Path("smd-core/fonts")
OUT = Path("desktop/gpui/fonts")
NAMES = {400: "Regular", 500: "Medium", 600: "SemiBold", 700: "Bold", 800: "ExtraBold"}
WANTED = {"Manrope.ttf": ("Manrope", [400, 500, 600, 700, 800]), "JetBrainsMono.ttf": ("JetBrains Mono", [400, 700])}

for source, (family, weights) in WANTED.items():
    for weight in weights:
        font = TTFont(SOURCES / source)
        static = instancer.instantiateVariableFont(font, {"wght": weight})
        style = NAMES[weight]
        names = static["name"]
        for record in list(names.names):
            if record.nameID in (1, 2, 3, 4, 6, 16, 17):
                names.removeNames(nameID=record.nameID)
        # RIBBI weights keep the family; others name it "Family Weight" for old readers.
        ribbi = weight in (400, 700)
        names.setName(family if ribbi else f"{family} {style}", 1, 3, 1, 0x409)
        names.setName(style if ribbi else "Regular", 2, 3, 1, 0x409)
        names.setName(f"{family.replace(' ', '')}-{style};static", 3, 3, 1, 0x409)
        names.setName(f"{family} {style}", 4, 3, 1, 0x409)
        names.setName(f"{family.replace(' ', '')}-{style}", 6, 3, 1, 0x409)
        names.setName(family, 16, 3, 1, 0x409)
        names.setName(style, 17, 3, 1, 0x409)
        static["OS/2"].usWeightClass = weight
        static["OS/2"].fsSelection = (static["OS/2"].fsSelection & ~0b1100001) | (0x20 if weight == 700 else 0x40 if weight == 400 else 0)
        static["head"].macStyle = 1 if weight == 700 else 0
        target = OUT / f"{family.replace(' ', '')}-{style}.ttf"
        static.save(target)
        print(target, target.stat().st_size)
