import re, sys
x = open(sys.argv[1], encoding="utf-8", errors="replace").read()
want = sys.argv[2].lower()
# The last match on screen: for tab names that is the navigation bar at the bottom.
found = None
for m in re.finditer(r'<node [^>]*>', x):
    n = m.group(0)
    t = (re.search(r' text="([^"]*)"', n) or [None, ""])[1] + " " + (re.search(r'content-desc="([^"]*)"', n) or [None, ""])[1]
    if want in t.lower():
        b = re.search(r'bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"', n)
        if b:
            x1, y1, x2, y2 = map(int, b.groups())
            if x2 > x1 and y2 > y1:
                found = ((x1 + x2) // 2, (y1 + y2) // 2)
if found:
    print(*found); sys.exit(0)
sys.exit(1)
