#!/usr/bin/env python3
"""Cuts the app's icon: a tile without a picture, with seams of light.

    python3 cut.py [folder]

From ../islands/icon, with a cut of this program's own: a trunk that branches,
and a branch that branches again, as repositories lie in one another. Seams
are lines from point to point (0 to 1 across and down); a facet is the points
round it and its colour. Two files come out: `branch.svg` is the finished
tile, for a README and the web; `AppIcon.icon/Assets/Branch.svg` is the whole
square, the one layer of the icon in Icon Composer.
"""
import sys
from pathlib import Path

# A bright edge, the colour itself, a deep shadow: the light comes from the top left.
C = {
    "amber": ("FFE7A0", "FFA51F", "A34700"), "orange": ("FFC58A", "FF6A2B", "8C2408"), "coral": ("FFAE9E", "F5414F", "7A0F2C"),
    "pink": ("FFA6D8", "E22C94", "650A50"), "violet": ("D3A8FF", "8A3BE8", "33116F"), "indigo": ("9A8CFF", "5B4FE8", "241C6E"),
    "teal": ("6FF0DC", "14A8C8", "0B3F66"),
}
# The root, where the trunk parts, where its branch parts again, and three ends.
ROOT, FORK, TWIG = (.40, 1), (.46, .62), (.68, .37)
LEFT, TOP, RIGHT = (0, .30), (.56, 0), (1, .20)
SEAMS = [(ROOT, FORK), (LEFT, FORK), (TWIG, FORK), (TOP, TWIG), (RIGHT, TWIG)]
FACETS = [
    ([LEFT, FORK, ROOT, (0, 1)], "indigo"),
    ([(0, 0), TOP, TWIG, FORK, LEFT], "teal"),
    ([TOP, (1, 0), RIGHT, TWIG], "amber"),
    ([RIGHT, (1, 1), ROOT, FORK, TWIG], "violet"),
]


def cut(facets, seams, full):
    x0, side = (0, 1024) if full else (100, 824)
    def at(p): return x0 + p[0] * side, x0 + p[1] * side
    def stop(o, c, a=None): return f'<stop offset="{o}" stop-color="#{c}"' + (f' stop-opacity="{a}"' if a is not None else "") + "/>"
    d, g = [], []
    for n, (shape, colour) in enumerate(facets):
        d.append(f'<linearGradient id="c{n}" x1=".1" y1="0" x2=".7" y2="1">' + "".join(stop(o, c) for o, c in zip((0, .5, 1), C[colour])) + "</linearGradient>")
        g.append('<path fill="url(#c%d)" d="M%sZ"/>' % (n, " L".join("%.1f %.1f" % at(p) for p in shape)))
    d.append(f'<radialGradient id="shine" cx=".25" cy=".05" r=".8">{stop(0, "FFF", .3)}{stop(.6, "FFF", 0)}</radialGradient>')
    g.append(f'<rect x="{x0}" y="{x0}" width="{side}" height="{side}" fill="url(#shine)"/>')
    # Brighter by the edge; between two points within the tile it is even.
    edge = lambda p: 0 in p or 1 in p
    for n, (a, b) in enumerate(seams):
        (ax, ay), (bx, by) = at(a), at(b)
        d.append(f'<linearGradient id="s{n}" gradientUnits="userSpaceOnUse" x1="{ax:.1f}" y1="{ay:.1f}" x2="{bx:.2f}" y2="{by:.2f}">{stop(0, "FFF", .55 if edge(a) else .3)}{stop(1, "FFF", .3)}</linearGradient>')
        g.append(f'<path stroke="url(#s{n})" stroke-width="{7.5 * side / 1024:.1f}" d="M{ax:.1f} {ay:.1f} L{bx:.1f} {by:.1f}"/>')
    body = "\n    ".join(g)
    if not full:
        d += [f'<linearGradient id="rim" x1="0" y1="0" x2="0" y2="1">{stop(0, "FFF", .5)}{stop(.5, "FFF", .06)}{stop(1, "FFF", .2)}</linearGradient>',
              '<clipPath id="tile"><rect x="100" y="100" width="824" height="824" rx="186"/></clipPath>',
              '<filter id="shadow" x="-30%" y="-30%" width="160%" height="170%"><feGaussianBlur stdDeviation="22"/><feOffset dy="22"/><feComponentTransfer><feFuncA type="linear" slope=".4"/></feComponentTransfer></filter>']
        body = f'<rect x="100" y="100" width="824" height="824" rx="186" fill="#{C[facets[-1][1]][2]}" filter="url(#shadow)"/>\n    <g clip-path="url(#tile)">\n    {body}\n    </g>\n    <rect x="102" y="102" width="820" height="820" rx="184" fill="none" stroke="url(#rim)" stroke-width="4"/>'
    defs = "\n    ".join(d)
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">\n  <defs>\n    {defs}\n  </defs>\n  <g>\n    {body}\n  </g>\n</svg>\n'


if __name__ == "__main__":
    here = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent
    (here / "AppIcon.icon/Assets").mkdir(parents=True, exist_ok=True)
    (here / "branch.svg").write_text(cut(FACETS, SEAMS, False))
    (here / "AppIcon.icon/Assets/Branch.svg").write_text(cut(FACETS, SEAMS, True))
