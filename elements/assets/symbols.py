"""Builds Symbols.ttf from the fonts of the Noto project.

    pip install fonttools==4.69.1
    python elements/assets/symbols.py

It takes the letters below from the version of Google Fonts in SOURCE and puts
them into one font. All sources are under the OFL without a reserved name.
"""

import io
import pathlib
import urllib.request

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont, newTable
from fontTools.ttLib.tables._c_m_a_p import cmap_format_12

SOURCE = "https://raw.githubusercontent.com/google/fonts/d50d12f162efc7bde4ce60f64b03949c56c9f317/ofl/"
UNITS = 1000
# As wide as the letters of Atkinson Hyperlegible Mono, 0.632 instead of 0.6.
MONO_SCALE = 0.632 / 0.6
# How far lines for boxes reach down and up, so that they touch the next row.
ROW = (-400, 1095)

EMOJIS = (
    "🌀🌈🌊🌍🌎🌏🌐🌕🌙🌞🌟🌡🌧🌨🌩🌪🌱🌲🌳🌴🌵🌷🌸🌹🌺🌻🌼🌽🌾🌿🍀🍁🍂🍃🍄"
    "🍅🍆🍇🍈🍉🍊🍋🍌🍍🍎🍏🍐🍑🍒🍓🍔🍕🍖🍗🍚🍜🍞🍟🍦🍩🍪🍫🍬🍭🍯🍰🍳🍴🍵🍷🍸🍺🍻🍽🍿"
    "🎀🎁🎂🎃🎄🎆🎈🎉🎊🎓🎖🎗🎙🎚🎛🎞🎟🎡🎢🎤🎥🎧🎨🎩🎫🎬🎭🎮🎯🎰🎱🎲🎳🎴🎵🎶🎷🎸🎹🎺🎻🎼"
    "🎾🎿🏀🏁🏃🏅🏆🏈🏉🏊🏋🏍🏎🏐🏒🏓🏔🏕🏖🏗🏝🏞🏠🏡🏢🏥🏦🏨🏪🏫🏭🏰🏳🏴🏷🏸🏹"
    "🐀🐁🐂🐄🐅🐇🐈🐉🐊🐋🐌🐍🐎🐐🐑🐒🐓🐔🐕🐖🐘🐙🐚🐛🐜🐝🐞🐟🐠🐡🐢🐣🐤🐥🐦🐧🐨🐪"
    "🐬🐭🐮🐯🐰🐱🐲🐳🐴🐵🐶🐷🐸🐹🐺🐻🐼🐾👀👁👂👆👇👈👉👊👋👌👍👎👏👑👓👕👗👞👟"
    "👤👥👨👩👪👶👷👸👻👽👾💀💉💊💍💎💓💔💕💙💚💛💜💡💢💣💤💥💦💧💨💪💬💭💯"
    "💰💲💳💵💸💹💻💼💽💾💿📁📂📃📄📅📆📇📈📉📊📋📌📍📎📏📐📓📔📕📖📗📘📙📚📜📝📞📡"
    "📢📣📤📥📦📧📨📩📫📬📮📰📱📲📶📷📸📹📺📻📼🔀🔁🔂🔃🔄🔇🔈🔉🔊🔋🔌🔍🔎🔐🔑🔒🔓🔔🔕🔖🔗🔙"
    "🔢🔥🔦🔧🔨🔩🔪🔫🔬🔭🔮🔴🔵🔶🔷🔸🔹🔺🔻🔼🔽🕐🕑🕒🕓🕔🕕🕖🕗🕘🕙🕚🕛🕯🕵🕶🕷🕸🕹"
    "🖊🖋🖌🖍🖐🖥🖨🖱🖼🗂🗃🗄🗑🗒🗓🗝🗡🗣🗨🗳🗺🗻🗼🗽"
    "😀😁😂😃😄😅😆😇😈😉😊😋😌😍😎😏😐😑😒😔😕😘😛😜😞😟😠😡😢😣😤😥😨😩😪😫😬😭😮😯😰😱"
    "😲😳😴😵😶😷🙁🙂🙃🙄🙈🙉🙊🙋🙌🙏🚀🚁🚂🚃🚄🚆🚇🚊🚌🚍🚑🚒🚓🚔🚕🚗🚘🚙🚚🚛🚜🚢🚤🚦🚧🚨🚩🚪🚫🚬"
    "🚲🚴🚶🚽🚿🛁🛑🛒🛠🛡🛢🛣🛤🛥🛩🛫🛬🛰🛳🛴🛵🛸🟠🟡🟢🟣🟤🟥🟦🟧🟨🟩🟪🟫"
    "🤍🤎🤏🤔🤖🤗🤝🤞🤣🤩🤷🥁🥇🥈🥉🥊🥋🥑🥒🥕🥚🥛🥝🥤🥦🥳🦀🦁🦄🦅🦆🦇🦈🦉🦊🦋🦌🦖🦘🦙🦜"
    "🧀🧁🧠🧡🧩🧪🧭🧮🧱🧲🧹🧺🧼🪁🪐🪑🪙🪜🪟🪣🪦🪨"
    "⌚⌛⌨⏏⏩⏪⏫⏬⏭⏮⏯⏰⏱⏲⏳⏸⏹⏺"
    "☁☂☃☄☎☔☕☘☝☠☢☣☮☯☹☺♨♿⚒⚓⚔⚖⚗⚛⚠⚡⚪⚫⚽⚾⛄⛅⛈⛏⛑⛓⛔⛪⛰⛱⛲⛳⛴⛵⛷⛸⛹⛺⛽"
    "🌄🌅🌆🌇🌉🌋🌌🌑🌒🌓🌔🌖🌗🌘🌛🌜🌝🌠🌤🌥🌦🌫🌬🌭🌮🌯🌰🌶🍙🍛🍝🍡🍣🍤🍧🍨🍱🍲🍶🍹🍼🍾🎅🎒🎠🎣🎦🎪"
    "🏂🏇🏌🏘🏙🏛🏜🏟🏧🏬🏮🏺🐆🐏🐗🐫🐿👂👃👄👅👔👖👙👜👠👢👦👧👮👰👱👴👵👹👺👼👿💃💄💇💋💌💏💐💑💖💗💘💝💞"
    "💩💫💱💶💷🔅🔆🔘🔝🔟🔣🔤🔲🔳🕊🕰🕳🕺🖖🖤🗞🗯🗿😓😖😗😙😚😝😦😧😸😹😺😻😼😽😾😿🙀🙅🙆🙇🚅🚉🚋🚎🚏🚐🚖"
    "🚠🚣🚥🚭🚮🚰🚷🚹🚺🛂🛋🛌🛍🛎🛏🛗🛝🛞🛶🛷🛹🛻🛼🤐🤑🤒🤓🤕🤘🤙🤚🤛🤜🤟🤠🤡🤢🤤🤥🤦🤧🤨🤪🤫🤬🤭🤮🤯🤴"
    "🤵🤸🤹🤺🤿🥀🥂🥃🥅🥌🥎🥏🥐🥓🥔🥖🥗🥘🥙🥜🥞🥟🥣🥧🥨🥩🥪🥬🥭🥮🥯🥰🥱🥲🥴🥵🥶🥺🦀🦂🦃🦍🦎🦏🦐🦑🦒🦓🦔🦕"
    "🦗🦚🦛🦝🦞🦟🦠🦢🦥🦦🦨🦩🦫🦴🦵🦶🦷🦸🦹🦾🧂🧃🧄🧅🧇🧊🧋🧍🧐🧑🧒🧓🧔🧗🧘🧙🧚🧛🧜🧝🧞🧟🧢🧣🧤🧥🧦🧨🧫🧬"
    "🧯🧰🧳🧴🧵🧶🧸🧻🧽🧾🩰🩳🩵🩶🩷🩸🩹🩺🪀🪂🪃🪄🪅🪓🪕🪖🪘🪚🪛🪞🪡🪤🪥🪧🪩🪫🪰🪱🪲🪳🪴🪵🪶🪷🪻🪽🪿"
    "🫀🫁🫂🫐🫑🫒🫖🫠🫡🫣🫧🫶"
    "‼⁉ℹ❔❕➰⤴⤵🃏🀄🆕🆗🆘🆚🅿"
    "✂✅✈✉✊✋✌✍✏✒✨❄❌❎❓❗❣❤➕➖➗⬛⬜⭐⭕"
)


def span(first, last):
    return "".join(map(chr, range(first, last + 1)))


# Noto Emoji shows the color of these with lines. They become solid, because
# `emoji.rs` knows their colors.
SOLID = "🔴🟠🟡🟢🔵🟣🟤⚫⚪🟥🟧🟨🟩🟦🟪🟫⬛⬜🩷🧡💛💚🩵💙💜🖤🩶🤍🤎🔶🔷🔸🔹🔺🔻⭐"

# The first source that has a letter gives it. The number is its weight.
PARTS = [
    ("notosansmono/NotoSansMono%5Bwdth%2Cwght%5D.ttf", 400, MONO_SCALE,
     span(0x2500, 0x259F)),
    ("notosansmath/NotoSansMath-Regular.ttf", None, 1.0,
     span(0x2190, 0x2199) + "↔↕↖↗↘↙↦↩↪↶↷↺↻⇄⇅⇆⇐⇑⇒⇓⇔⇦⇧⇨⇩⟵⟶⟷⏎"
     "↰↱↲↳↴↵⇪ΑΒΓ∆ΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩαβγδεζηθικλμνξοπρςστυφχψω≤≥≠≈≪≫∞√∑∏∫∂∇∈∉∩∪⊂⊃∧∨∀∃∅∠⊥∥∝⊕⊗′″"
     "⌀⌈⌉⌊⌋♀♂◧◨▤▥▦▧▨▩◯◻◼◽◾⬟⬠⬡⬢⬤〰"),
    ("notosanssymbols/NotoSansSymbols%5Bwght%5D.ttf", 500, 1.0, "⚐⚑⚙♲♻⚲☽☾♩♪♫♬♭♯⌂" + span(0x2460, 0x2473)
     + span(0x2648, 0x2653) + span(0x2776, 0x277F) + "☪☸✝✡⚕⚜⚧"),
    ("notosanssymbols2/NotoSansSymbols2-Regular.ttf", None, 1.0,
     span(0x2654, 0x2667) + span(0x2680, 0x2685) + "★☆✓✔✕✖✗✘●○◉◎◌◍◐◑◒◓■□▢▣▪▫▬▭▮▯▲△▴▵▶▷▸▹►▼▽▾▿◀◁◂◃◄◆◇◈◊◢◣◤◥◦"
     "✄✐✴✳✿❅❆❇⏴⏵⏶⏷☛☞⛀⛁⛂⛃☀☰☱☲☳☴☵☶☷⚿☐☑☒❖✎✚✛✜✦✧✱✶✷✹❀❁❂❍❏❑❒❚❤❯❮➔➜➤⌘⌥⌫⏻⏼"),
    ("notoemoji/NotoEmoji%5Bwght%5D.ttf", 400, 1.0, EMOJIS),
]


def largest(value):
    """The outer shape of a letter."""
    shapes = []
    for step in value:
        if step[0] == "moveTo":
            shapes.append([])
        shapes[-1].append(step)

    def size(shape):
        pen = BoundsPen(None)
        for name, points in shape:
            getattr(pen, name)(*points)
        left, bottom, right, top = pen.bounds
        return (right - left) * (top - bottom)

    return max(shapes, key=size)


def main():
    glyphs, widths, letters = {".notdef": TTGlyphPen(None).glyph()}, {".notdef": (UNITS, 0)}, {}
    for file, weight, scale, wanted in PARTS:
        with urllib.request.urlopen(SOURCE + file) as answer:
            font = TTFont(io.BytesIO(answer.read()))
        names = font.getBestCmap()
        source = font.getGlyphSet(location={"wght": weight} if weight else None)
        scale *= UNITS / font["head"].unitsPerEm
        height, up = scale, 0
        if "│" in wanted:
            line = BoundsPen(source)
            source[names[ord("│")]].draw(line)
            _, bottom, _, top = line.bounds
            height = (ROW[1] - ROW[0]) / (top - bottom)
            up = ROW[0] - bottom * height
        for letter in map(ord, wanted):
            if letter in letters or letter not in names:
                continue
            drawing = DecomposingRecordingPen(source)
            source[names[letter]].draw(drawing)
            if chr(letter) in SOLID:
                drawing.value = largest(drawing.value)
            pen = TTGlyphPen(None)
            drawing.replay(TransformPen(pen, (scale, 0, 0, height, 0, up)))
            name = f"u{letter:04X}"
            letters[letter] = name
            glyphs[name] = pen.glyph()
            widths[name] = (round(source[names[letter]].width * scale), 0)
        missing = [letter for letter in wanted if ord(letter) not in letters]
        print(file, "lacks", " ".join(missing) or "nothing")

    order = [".notdef"] + [letters[letter] for letter in sorted(letters)]
    builder = FontBuilder(UNITS, isTTF=True)
    builder.setupGlyphOrder(order)
    builder.setupGlyf(glyphs)
    for name in order:
        widths[name] = (widths[name][0], getattr(builder.font["glyf"][name], "xMin", 0))
    builder.setupHorizontalMetrics(widths)
    builder.setupHorizontalHeader(ascent=950, descent=-250)
    builder.setupPost(keepGlyphNames=False)
    builder.setupNameTable({
        "copyright": "Copyright 2013 Google LLC, 2022 The Noto Project Authors",
        "familyName": "EvolOS Symbols",
        "styleName": "Regular",
        "licenseDescription": "SIL Open Font License, Version 1.1",
        "licenseInfoURL": "https://openfontlicense.org",
    })
    # `symbols.rs` reads only this kind of table.
    table = cmap_format_12(12)
    table.platformID, table.platEncID, table.language, table.cmap = 3, 10, 0, letters
    builder.font["cmap"] = newTable("cmap")
    builder.font["cmap"].tableVersion, builder.font["cmap"].tables = 0, [table]
    builder.font["head"].created = builder.font["head"].modified = 0
    builder.font.recalcTimestamp = False
    target = pathlib.Path(__file__).with_name("Symbols.ttf")
    builder.save(target)
    print(len(letters), "letters,", target.stat().st_size, "bytes")


main()
