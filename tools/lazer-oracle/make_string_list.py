"""Builds reference/golden/string-compare/strings.txt, the input of the oracle command `string-compare`: real titles, artists, creators and
sources of the beatmaps in reference/maps and in the lazer test resources, plus a hand-made list of the cases the group-title tie-break of song
select meets (accents, symbols, digits, kana, CJK, mixed case, full width). Never reads the player's library. Run from anywhere:
    python -I tools/lazer-oracle/make_string_list.py
"""
import pathlib, re, random

root = pathlib.Path(__file__).resolve().parents[2]
fields = ("Title", "TitleUnicode", "Artist", "ArtistUnicode", "Creator", "Source")
found = {}


def read(path):
    try:
        text = path.read_text(encoding="utf-8-sig")
    except (UnicodeDecodeError, OSError):
        return
    for line in text.splitlines():
        m = re.match(r"(\w+):(.*)$", line)
        if m and m[1] in fields and m[2].strip():
            found[m[2].strip()] = True
        if line.startswith("[Events]"):
            break


for p in sorted((root / "reference/maps").glob("*.osu")):
    read(p)
for p in sorted((root / "reference/upstream/osu").rglob("*.osu")):
    read(p)

hand = """
A
a
B
b
Z
z
0
1
2
9
10
100
2nd
３
１０
Ａ
ａ
Ｂ
_
-
.
!
!!
~
(
)
[
]
&
'
"
#
$
%
*
+
,
/
:
;
<
=
>
?
@
\
^
`
{
|
}
 
  leading space
trailing space 
a b
ab
a-b
a_b
a.b
a'b
résumé
resume
Resume
RESUME
résume
resumé
cafe
café
Café
café
CAFE
naïve
naive
Zebra
Ärger
Arger
Ångström
Angstrom
Öl
Ol
Über
Uber
Æsir
Aesir
Œuvre
Oeuvre
ß
ss
Straße
Strasse
Ł
Łódź
Lodz
Ñandú
Nandu
Çiçek
Cicek
İstanbul
Istanbul
ıstanbul
Đorđe
Dorde
Ørsted
Orsted
Ðe
þorn
Thorn
ǅ
ǆ
Ǆ
œ
æ
ﬁ
fi
ﬂ
fl
ａｂｃ
ＡＢＣ
abc
ABC
Abc
aBc
あ
ぁ
い
ア
ァ
イ
ｱ
ｲ
が
か
ガ
カ
ゔ
ヴ
う
ウ
きゃ
キャ
ん
ン
ー
ー あ
ヽ
ゝ
ゞ
ヾ
ひらがな
ヒラガナ
ﾋﾗｶﾞﾅ
カタカナ
漢字
漢
日本語
日本
日
月
火
水
木
金
土
東方
東方Project
東京
京都
大阪
愛
愛してる
あいうえお
アイウエオ
アニメ
Anime
anime
한국어
가
나
ㄱ
ㅏ
Привет
привет
Ёлка
Елка
Ελληνικά
αβγ
עברית
العربية
ไทย
हिन्दी
🎵
🎵 a
♪
♪ a
♥
☆
★
☆ a
★ a
Ω
Ω a
№
㈱
①
②
１
２
Ⅰ
Ⅱ
½
¼
²
³
µ
μ
™
©
®
°
±
×
÷
¿
¡
«
»
“
”
‘
’
…
—
–
‐
・
「
」
『
』
、
。
〜
～
！
？
１２３
123
12
1 2
1-2
1_2
1.2
a1
a10
a2
A1
A10
A2
Maps
maps
MAPS
Mapper
mapper
Mapper2
Mapper 2
Mapper_2
Mapper-2
Mapper.2
Hatsune Miku
hatsune miku
HATSUNE MIKU
初音ミク
初音 ミク
Vocaloid
VOCALOID
ボーカロイド
Touhou
touhou
TOUHOU
Re:Zero
Re：Zero
Re Zero
ReZero
Re-Zero
Re=Zero
Re:Zero kara
NieR:Automata
NieR Automata
Nier
nier
Dark Souls
Dark Souls III
Dark Souls 3
Dark Souls II
Dark Souls 2
The Legend of Zelda
Legend of Zelda
the legend of zelda
Zelda
""".strip("\n").split("\n")
# a line that is only a space or a space-led string survives the empty-line filter of the oracle (it keeps non-empty lines only)
strings = list(found)
random.Random(20261208).shuffle(strings)
nonascii = [s for s in strings if not s.isascii()]
ascii_ = [s for s in strings if s.isascii()]
chosen = nonascii[:150] + ascii_[:150]
seen, out = set(), []
for s in hand + chosen:
    s = s.replace("\u0301", "́")
    if s and s not in seen and "\n" not in s and "\r" not in s:
        seen.add(s)
        out.append(s)
dest = root / "reference/golden/string-compare"
dest.mkdir(parents=True, exist_ok=True)
(dest / "strings.txt").write_text("\n".join(out) + "\n", encoding="utf-8")
print(f"{len(out)} strings ({len(found)} found in .osu files, {len(nonascii)} non-ASCII) -> {dest / 'strings.txt'}")
