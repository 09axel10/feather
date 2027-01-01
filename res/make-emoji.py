# Builds emoji.bin: the emoji Windows' own font can draw in colour, with their Unicode names and a few extra words to find them by.
import os, struct, unicodedata, zlib
d = open(os.environ['WINDIR'] + '/Fonts/seguiemj.ttf', 'rb').read()
u16 = lambda o: struct.unpack('>H', d[o:o+2])[0]; u32 = lambda o: struct.unpack('>I', d[o:o+4])[0]
t = {d[12+16*i:16+16*i]: u32(20+16*i) for i in range(u16(4))}
o = t[b'COLR']; colour = {u16(o+u32(o+4)+6*i) for i in range(u16(o+2))}
m = {}; c = t[b'cmap']
for i in range(u16(c+2)):
    s = c + u32(c+8+8*i)
    if u16(s) == 12:
        for j in range(u32(s+12)):
            a, b, g = struct.unpack('>III', d[s+16+12*j:s+28+12*j]); m.update((k, g+k-a) for k in range(a, b+1))
E = [k for k in sorted(m) if m[k] in colour and k > 0xff]
def R(s):
    v = []
    for p in s.split():
        a, _, b = p.partition('-'); v += range(int(a, 16), int(b or a, 16)+1)
    return v
# Places in the list; what is named first comes first. Everything left over is a sign.
CATS = [
 ('Smileys', R('1F600-1F644 1F910-1F917 1F920-1F92F 1F970-1F976 1F978-1F97A 1F9D0 1FAE0-1FAEA 263A 2639 1F47F 1F479-1F47E 1F480 2620 1F4A9 1F648-1F64A 2764 1F493-1F49F 1F5A4 1F90D 1F90E 1F9E1 1FA75-1FA77 2763 1F494 1F48B 1F4AF 1F4A2-1F4A6 1F4A8 1F4AB-1F4AD 1F5E8 1F5EF')),
 ('People', R('1F44A-1F450 1F446-1F449 1F440-1F445 1F44D 1F44E 1F590 1F595 1F596 1F64B-1F64F 1F645-1F647 1F90C 1F90F 1F918-1F91F 1F932 1F933 1F9B4-1F9B7 1F9BB 1F9BE 1F9BF 1F9E0 1FAC0-1FAC8 1FAF0-1FAF8 1F4AA 261D 270A-270D 1F464-1F478 1F47C 1F481-1F487 1F574 1F575 1F57A 1F483 1F926 1F930 1F931 1F934-1F939 1F93C-1F93E 1F977 1F9B8 1F9B9 1F9CC-1F9CF 1F9D1-1F9DF 1F9D6 1F6B6 1F6CC 1F6C0 1F3C2-1F3C4 1F3C7 1F3CA-1F3CC 26F9 1F6A3 1F6B4 1F6B5 1F463 1F5E3 1F485 26F7')),
 ('Nature', R('1F400-1F43F 1F980-1F9AE 1FAB0-1FABF 1FACE 1FACF 1F330-1F335 1F337-1F33C 1F33E-1F344 1F300-1F32C 1F490 1F4AE 1F525 1F4A7 2600-2604 26C4 26C5 26C8 2614 2744 26A1 2B50 1F54A 1F578 1F577 1F38B 1F38D 1F940 1FAD9 1F9EC')),
 ('Food', R('1F345-1F37F 1F32D-1F32F 1F336 1F950-1F96F 1F9C0-1F9CB 1FAD0-1FADF 1F942-1F944 1F382 2615 1F52A 1F3FA')),
 ('Places', R('1F680-1F6A2 1F6A4-1F6AA 1F6B2 1F6D0-1F6D2 1F6D5-1F6EC 1F6F0-1F6FC 1F3D4-1F3F0 1F5FA-1F5FF 1F3A0-1F3A2 1F3AA 1F492 1F54B-1F54D 2693 26EA 26F2-26F5 26FA 26FD 26E9 26F0 26F1 2708 2668 1F9ED 1F6CE 1F55B-1F567 1F550-1F55A')),
 ('Things', R('26BD 26BE 1F380-1F39F 1F3A3-1F3D3 1F3F8-1F3FF 1F93A 1F93F 1F941 1F945-1F94F 1F4A1 1F484 1F488-1F48A 1F48C-1F48F 1F4B0-1F4FF 1F451-1F462 1F501-1F54E 1F56F-1F5FF 1F6AC 1F6BD 1F6BF 1F6C1 1F6CB-1F6CF 1F6E0 1F6E1 1F9AF-1F9BD 1F9E2-1F9FF 1FA70-1FAAF 1F4A3 231A 231B 2328 23F0-23F3 2692-2699 26B0 26B1 26CF 26D1 26D3 260E 2702 2709 270F 2712 1F0CF 1F004 265F 1F4B4 2728 1F97B-1F97F')),
]
MORE = {0x1F602:'lol haha laugh cry', 0x1F923:'lol rofl laugh', 0x1F600:'happy', 0x1F642:'happy', 0x1F60A:'happy blush', 0x1F60D:'love', 0x1F618:'love kiss', 0x1F970:'love', 0x1F62D:'cry sad', 0x1F622:'cry sad', 0x1F61E:'sad', 0x1F641:'sad', 0x1F620:'mad', 0x1F621:'mad angry', 0x1F92C:'swear angry', 0x1F44D:'like yes ok good', 0x1F44E:'dislike no bad', 0x1F64F:'please thanks pray', 0x1F44F:'bravo applause', 0x1F525:'hot lit flame', 0x1F389:'congratulations celebrate tada birthday', 0x1F382:'cake', 0x2764:'love red', 0x1F4AF:'100 perfect', 0x1F937:'dunno', 0x1F926:'facepalm', 0x1F914:'hmm', 0x1F60E:'cool', 0x1F440:'look see', 0x1F4A9:'shit', 0x1F680:'launch', 0x2705:'yes done ok', 0x274C:'no wrong', 0x1F44B:'hello hi bye', 0x1F4AA:'strong muscle', 0x1F44C:'perfect', 0x1F643:'silly', 0x1F609:'wink', 0x1F631:'omg scared', 0x1F92F:'mind blown', 0x1F634:'tired zzz', 0x1F912:'sick ill', 0x1F973:'party birthday', 0x1F4BB:'laptop computer pc', 0x1F4F1:'phone', 0x1F4E7:'mail', 0x2709:'mail', 0x1F697:'car', 0x1F4A1:'idea', 0x1F4C5:'date', 0x26A0:'careful', 0x1F6D1:'stop', 0x1F91D:'deal', 0x1F44A:'punch', 0x270C:'peace', 0x1F91E:'luck', 0x1F918:'rock', 0x1F595:'rude', 0x1F47B:'halloween', 0x1F383:'halloween pumpkin', 0x1F384:'xmas', 0x1F381:'gift', 0x1F436:'dog', 0x1F431:'cat', 0x1F43E:'dog cat', 0x1F4C1:'folder', 0x1F512:'secure', 0x1F4B0:'money', 0x1F4B8:'money', 0x1F605:'phew', 0x1F62C:'awkward', 0x1F644:'whatever', 0x1F97A:'puppy eyes please', 0x1FAE1:'salute', 0x1F480:'dead'}
# These are drawn in black unless the "as a picture" mark follows.
PLAIN = set(R('1F321 1F324-1F32C 1F336 1F37D 1F396 1F397 1F399-1F39B 1F39E 1F39F 1F3CB-1F3CE 1F3D4-1F3DF 1F3F3 1F3F5 1F3F7 1F43F 1F441 1F4FD 1F549 1F54A 1F56F 1F570 1F573-1F579 1F587 1F58A-1F58D 1F590 1F5A5 1F5A8 1F5B1 1F5B2 1F5BC 1F5C2-1F5C4 1F5D1-1F5D3 1F5DC-1F5DE 1F5E1 1F5E3 1F5E8 1F5EF 1F5F3 1F5FA 1F6CB 1F6CD-1F6CF 1F6E0-1F6E5 1F6E9 1F6F0 1F6F3 1F170 1F171 1F17E 1F17F 1F202 1F237'))
SIGNS = '€£¥¢₹₽₩₿°§¶†‡•…–—«»„“”‘’‹›¡¿©®™←→↑↓↔↕⇐⇒⇔±×÷≈≠≤≥∞√∑∏∫∂∆µπΩαβγδεθλσφψω¹²³½¼¾⅓⅔⅛‰№✓✗★☆●○■□▲△▼▽◆◇♠♣♥♦♪♫♭♯♀♂'
seen = set(); out = []
def line(s, k): seen.add(k); out.append(s + '\t' + (unicodedata.name(chr(k)).lower() + '|' + MORE.get(k, '')).strip('|'))
for name, v in CATS:
    out.append('#' + name)
    for k in v:
        if k in m and m[k] in colour and k not in seen and not 0x1F3FB <= k <= 0x1F3FF: line(chr(k) + ('\ufe0f' if k < 0x10000 or k in PLAIN else ''), k)
out.append('#Signs')
for k in E:
    if k not in seen and not 0x1F3FB <= k <= 0x1F3FF and k not in map(ord, SIGNS): line(chr(k) + ('\ufe0f' if k < 0x10000 or k in PLAIN else ''), k)
out.append('#Letters'); seen = set()
for c in SIGNS: line(c, ord(c))
b = '\n'.join(out).encode(); z = zlib.compress(b, 9); open(os.path.dirname(os.path.abspath(__file__)) + '/emoji.bin', 'wb').write(struct.pack('<I', len(b)) + z); print(len(out), 'lines', len(b), '->', len(z))
