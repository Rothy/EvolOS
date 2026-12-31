"""Writes the table of time zones in abilities/time/zones from the IANA database.

Run it again after a new release: put its version and the hash of the package
below, and move START forward to the day of the release.
"""

import hashlib
import io
import re
import struct
import subprocess
import sys
import tempfile
import urllib.request
import zipfile
import zoneinfo
from datetime import UTC, datetime, timedelta
from functools import cache
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from build import ROOT, find_cargo  # noqa: E402

RELEASE = "2026f"
PACKAGE = (
    "https://files.pythonhosted.org/packages/0a/66/"
    "9a06c2227fedfd4919f0eaaa8b94377d9730882a7e4f95823c9a331ab5e1/tzdata-2026.6-py2.py3-none-any.whl"
)
SHA_256 = "0a10eec6e13ef16b627fabed9a5f2ba61a62b1c67f327305f4e7e412a70b4aec"
SOURCE = ROOT / "abilities" / "time" / "zones" / "src"
HEADER = f"//! Written by `tools/zones.py` from release {RELEASE} of the IANA time zone database.\n\n"

START, END = datetime(2026, 11, 2, tzinfo=UTC), datetime(2038, 1, 1, tzinfo=UTC)
HOUR = timedelta(hours=1)

# The zones to choose from and what else people may look for. The names of the
# countries are added from the database.
ZONES = {
    "UTC": "GMT, Universal time",
    # Europe
    "Atlantic/Azores": "Ponta Delgada",
    "Atlantic/Canary": "Las Palmas, Tenerife",
    "Atlantic/Faroe": "Tórshavn",
    "Atlantic/Madeira": "Funchal",
    "Atlantic/Reykjavik": "",
    "Europe/Amsterdam": "Rotterdam, The Hague, Holland",
    "Europe/Athens": "Thessaloniki",
    "Europe/Belgrade": "Novi Sad, Pristina, Kosovo",
    "Europe/Berlin": "Munich, München, Hamburg, Cologne, Köln, Frankfurt, Stuttgart, Düsseldorf, Leipzig, Dresden, Deutschland",
    "Europe/Bratislava": "Košice",
    "Europe/Brussels": "Antwerp, Ghent",
    "Europe/Bucharest": "Cluj",
    "Europe/Budapest": "Debrecen",
    "Europe/Chisinau": "",
    "Europe/Copenhagen": "København, Aarhus",
    "Europe/Dublin": "Cork",
    "Europe/Helsinki": "Espoo, Tampere",
    "Europe/Istanbul": "Ankara, Izmir, Türkiye",
    "Europe/Kaliningrad": "",
    "Europe/Kyiv": "Kiev, Kharkiv, Odesa, Lviv",
    "Europe/Lisbon": "Porto, Lisboa",
    "Europe/Ljubljana": "Maribor",
    "Europe/London": "United Kingdom, UK, England, Scotland, Wales, Northern Ireland, Manchester, Birmingham, Edinburgh, Glasgow, Belfast",
    "Europe/Luxembourg": "",
    "Europe/Madrid": "Barcelona, Valencia, Seville, España",
    "Europe/Malta": "Valletta",
    "Europe/Minsk": "",
    "Europe/Moscow": "Saint Petersburg",
    "Europe/Oslo": "Bergen",
    "Europe/Paris": "Marseille, Lyon, Toulouse, Nice, Strasbourg",
    "Europe/Podgorica": "",
    "Europe/Prague": "Praha, Brno, Czechia",
    "Europe/Riga": "",
    "Europe/Rome": "Roma, Milan, Milano, Naples, Turin, Florence, Venice, Italia",
    "Europe/Samara": "",
    "Europe/Sarajevo": "",
    "Europe/Skopje": "",
    "Europe/Sofia": "Plovdiv",
    "Europe/Stockholm": "Gothenburg, Göteborg, Malmö, Sverige",
    "Europe/Tallinn": "",
    "Europe/Tirane": "Tirana",
    "Europe/Vienna": "Wien, Graz, Linz, Salzburg, Innsbruck, Österreich",
    "Europe/Vilnius": "Kaunas",
    "Europe/Warsaw": "Warszawa, Kraków, Gdańsk, Wrocław, Poznań",
    "Europe/Zagreb": "Split",
    "Europe/Zurich": "Zürich, Geneva, Genève, Basel, Bern, Lausanne, Schweiz",
    # Africa
    "Africa/Abidjan": "Ivory Coast",
    "Africa/Accra": "",
    "Africa/Addis_Ababa": "",
    "Africa/Algiers": "Oran",
    "Africa/Cairo": "Alexandria",
    "Africa/Casablanca": "Rabat, Marrakesh",
    "Africa/Dakar": "",
    "Africa/Johannesburg": "Cape Town, Pretoria, Durban",
    "Africa/Khartoum": "",
    "Africa/Kinshasa": "",
    "Africa/Lagos": "Abuja",
    "Africa/Lubumbashi": "",
    "Africa/Maputo": "",
    "Africa/Nairobi": "Mombasa",
    "Africa/Tripoli": "",
    "Africa/Tunis": "",
    "Africa/Windhoek": "",
    "Atlantic/Cape_Verde": "Praia",
    "Indian/Mauritius": "Port Louis",
    # Asia
    "Asia/Almaty": "Astana",
    "Asia/Amman": "",
    "Asia/Baghdad": "Basra",
    "Asia/Baku": "",
    "Asia/Bangkok": "Phuket, Chiang Mai",
    "Asia/Beirut": "",
    "Asia/Colombo": "",
    "Asia/Damascus": "",
    "Asia/Dhaka": "Chittagong",
    "Asia/Dubai": "Abu Dhabi, UAE",
    "Asia/Gaza": "",
    "Asia/Hebron": "Ramallah, West Bank",
    "Asia/Ho_Chi_Minh": "Hanoi, Saigon",
    "Asia/Hong_Kong": "",
    "Asia/Hovd": "",
    "Asia/Irkutsk": "",
    "Asia/Jakarta": "Bandung, Java, Sumatra",
    "Asia/Jayapura": "Papua",
    "Asia/Jerusalem": "Tel Aviv, Haifa",
    "Asia/Kabul": "",
    "Asia/Kamchatka": "",
    "Asia/Karachi": "Lahore, Islamabad",
    "Asia/Kathmandu": "",
    "Asia/Kolkata": "Mumbai, Delhi, New Delhi, Bangalore, Chennai, Hyderabad, Calcutta",
    "Asia/Krasnoyarsk": "",
    "Asia/Kuala_Lumpur": "",
    "Asia/Magadan": "",
    "Asia/Makassar": "Bali, Denpasar",
    "Asia/Manila": "Cebu",
    "Asia/Nicosia": "Limassol",
    "Asia/Novosibirsk": "",
    "Asia/Omsk": "",
    "Asia/Pyongyang": "",
    "Asia/Riyadh": "Jeddah, Mecca",
    "Asia/Seoul": "Busan",
    "Asia/Shanghai": "Beijing, Shenzhen, Guangzhou, Chengdu",
    "Asia/Singapore": "",
    "Asia/Taipei": "Kaohsiung",
    "Asia/Tashkent": "Samarkand",
    "Asia/Tbilisi": "",
    "Asia/Tehran": "Isfahan, Mashhad",
    "Asia/Tokyo": "Osaka, Kyoto, Yokohama, Nagoya, Sapporo",
    "Asia/Ulaanbaatar": "",
    "Asia/Vladivostok": "",
    "Asia/Yakutsk": "",
    "Asia/Yangon": "Rangoon, Burma",
    "Asia/Yekaterinburg": "",
    "Asia/Yerevan": "",
    "Indian/Maldives": "Malé",
    # America
    "America/Adak": "Aleutian Islands",
    "America/Anchorage": "Alaska, Juneau",
    "America/Argentina/Buenos_Aires": "Córdoba, Rosario",
    "America/Asuncion": "",
    "America/Bogota": "Medellín, Cali",
    "America/Cancun": "",
    "America/Caracas": "",
    "America/Chicago": "Central time, Texas, Houston, Dallas, Austin, Minneapolis, New Orleans",
    "America/Ciudad_Juarez": "",
    "America/Costa_Rica": "San José",
    "America/Denver": "Mountain time, Colorado, Salt Lake City",
    "America/Edmonton": "Calgary, Alberta",
    "America/Guatemala": "",
    "America/Guayaquil": "Quito",
    "America/Halifax": "Nova Scotia",
    "America/Havana": "",
    "America/Hermosillo": "Sonora, Mazatlán, Culiacán",
    "America/Jamaica": "Kingston",
    "America/La_Paz": "",
    "America/Lima": "",
    "America/Los_Angeles": "Pacific time, California, San Francisco, San Diego, Seattle, Las Vegas, Portland",
    "America/Manaus": "Amazonas",
    "America/Mexico_City": "Guadalajara",
    "America/Miquelon": "",
    "America/Montevideo": "",
    "America/New_York": "Eastern time, Washington, Boston, Philadelphia, Atlanta, Miami, Florida, Detroit",
    "America/Noronha": "",
    "America/Nuuk": "",
    "America/Panama": "",
    "America/Phoenix": "Arizona",
    "America/Puerto_Rico": "San Juan",
    "America/Punta_Arenas": "Patagonia",
    "America/Rankin_Inlet": "Nunavut",
    "America/Regina": "Saskatchewan",
    "America/Rio_Branco": "Acre",
    "America/Santiago": "Valparaíso",
    "America/Santo_Domingo": "",
    "America/Sao_Paulo": "São Paulo, Rio de Janeiro, Brasília, Salvador",
    "America/St_Johns": "Newfoundland",
    "America/Tijuana": "",
    "America/Toronto": "Ottawa, Montreal, Montréal, Quebec, Ontario",
    "America/Vancouver": "Victoria, British Columbia",
    "America/Winnipeg": "Manitoba",
    "Atlantic/Bermuda": "Hamilton",
    # Australia, the Pacific and Antarctica
    "Antarctica/Troll": "",
    "Australia/Adelaide": "South Australia",
    "Australia/Brisbane": "Queensland, Cairns, Gold Coast",
    "Australia/Darwin": "Northern Territory",
    "Australia/Eucla": "",
    "Australia/Hobart": "Tasmania",
    "Australia/Lord_Howe": "",
    "Australia/Melbourne": "Victoria",
    "Australia/Perth": "Western Australia",
    "Australia/Sydney": "New South Wales, Canberra",
    "Pacific/Apia": "",
    "Pacific/Auckland": "Wellington, Christchurch",
    "Pacific/Bougainville": "",
    "Pacific/Chatham": "",
    "Pacific/Easter": "",
    "Pacific/Fiji": "Suva",
    "Pacific/Galapagos": "",
    "Pacific/Gambier": "",
    "Pacific/Guadalcanal": "",
    "Pacific/Guam": "",
    "Pacific/Honolulu": "Hawaii",
    "Pacific/Kiritimati": "",
    "Pacific/Marquesas": "",
    "Pacific/Niue": "",
    "Pacific/Norfolk": "",
    "Pacific/Noumea": "",
    "Pacific/Pago_Pago": "",
    "Pacific/Pitcairn": "",
    "Pacific/Port_Moresby": "",
    "Pacific/Tahiti": "Papeete",
    "Pacific/Tarawa": "",
    "Pacific/Tongatapu": "",
}

# Countries without a zone above, and a zone above that shows the same time.
SAME_TIME = {
    "Africa/Abidjan": "BF GM GN GW LR ML MR SH SL ST TG",
    "Africa/Johannesburg": "LS SZ",
    "Africa/Lagos": "AO BJ CF CG CM GA GQ NE TD",
    "Africa/Casablanca": "EH",
    "Africa/Maputo": "BI BW MW RW SS ZM ZW",
    "Africa/Nairobi": "DJ ER KM MG SO TZ UG YT",
    "America/Costa_Rica": "BZ HN NI SV",
    "America/Jamaica": "KY",
    "America/New_York": "BS HT TC",
    "America/Noronha": "GS",
    "America/Puerto_Rico": "AG AI AW BB BL BQ CW DM GD GP KN LC MF MQ MS SX TT VC VG VI",
    "America/La_Paz": "GY",
    "America/Sao_Paulo": "FK GF SR",
    "Asia/Bangkok": "CX KH LA",
    "Asia/Dhaka": "BT IO KG",
    "Asia/Dubai": "OM RE SC",
    "Asia/Kuala_Lumpur": "BN",
    "Asia/Riyadh": "BH KW QA YE",
    "Asia/Shanghai": "MO",
    "Asia/Tashkent": "TF TJ TM",
    "Asia/Tokyo": "PW TL",
    "Asia/Yangon": "CC",
    "Europe/Helsinki": "AX",
    "Europe/London": "GG IM JE",
    "Europe/Madrid": "AD GI",
    "Europe/Oslo": "SJ",
    "Europe/Paris": "MC",
    "Europe/Rome": "SM VA",
    "Europe/Zurich": "LI",
    "Pacific/Fiji": "MH NR TV UM WF",
    "Pacific/Guadalcanal": "FM VU",
    "Pacific/Guam": "MP",
    "Pacific/Tahiti": "CK",
    "Pacific/Tongatapu": "TK",
}

# The database shortens some names in a way nobody would type.
COUNTRIES = {
    "AE": "United Arab Emirates",
    "AS": "American Samoa",
    "CD": "Democratic Republic of the Congo",
    "CF": "Central African Republic",
    "CG": "Republic of the Congo",
    "CI": "Côte d'Ivoire",
    "CZ": "Czech Republic",
    "GB": "Great Britain",
    "KP": "North Korea",
    "KR": "South Korea",
    "MM": "Myanmar",
    "US": "United States, USA",
    "VG": "British Virgin Islands",
    "VI": "US Virgin Islands",
    "WS": "Samoa",
}


def download() -> bytes:
    with urllib.request.urlopen(PACKAGE, timeout=60) as source:
        package = source.read()
    if hashlib.sha256(package).hexdigest() != SHA_256:
        sys.exit("The download is not the expected package.")
    return package


def rows(file: Path) -> list[list[str]]:
    lines = file.read_text(encoding="utf-8").splitlines()
    return [line.split("\t") for line in lines if line and not line.startswith("#")]


def offset(zone: zoneinfo.ZoneInfo, moment: datetime) -> int:
    minutes, rest = divmod(moment.astimezone(zone).utcoffset(), timedelta(minutes=1))
    assert not rest, f"{zone.key} has an offset with seconds"
    return minutes


@cache
def changes(name: str) -> tuple[tuple[int, int], ...]:
    """The offset at START and every later one with its time, found hour by hour."""
    zone = zoneinfo.ZoneInfo(name)
    before = offset(zone, START)
    found = [(int(START.timestamp()), before)]
    moment = START
    while moment < END:
        after = offset(zone, moment + HOUR)
        if after != before:
            exact = next(
                time
                for time in (moment + timedelta(minutes=minute) for minute in range(1, 61))
                if offset(zone, time) == after
            )
            found.append((int(exact.timestamp()), after))
            before = after
        moment += HOUR
    return tuple(found)


def minutes(text: str) -> int:
    sign = -1 if text.startswith("-") else 1
    hour, minute, *_ = [*text.lstrip("+-").split(":"), "0"]
    return sign * (int(hour) * 60 + int(minute))


def rule(name: str, folder: Path) -> tuple[int, tuple | None]:
    """The rule for all years at the end of the file: `CET-1CEST,M3.5.0,M10.5.0/3`."""
    footer = (folder / name).read_bytes().rstrip(b"\n").rsplit(b"\n", 1)[-1].decode()
    clock, *days = footer.split(",")
    word, time = r"(?:<[^>]+>|[A-Za-z]+)", r"([+-]?[\d:]+)"
    normal, other = re.fullmatch(f"{word}{time}(?:{word}{time}?)?", clock).groups()
    # The database counts offsets to the west.
    standard = -minutes(normal)
    if not days:
        return standard, None
    summer = -minutes(other) if other else standard + 60
    start, end = (
        (*map(int, day.removeprefix("M").split(".")), minutes(time or "2"))
        for day, _, time in (text.partition("/") for text in days)
    )
    if summer < standard:  # Ireland calls its winter the exception.
        return summer, (standard, end, start)
    return standard, (summer, start, end)


def exceptions(name: str, folder: Path, found: tuple) -> list[tuple[int, int]]:
    """What the file lists one by one, because the rule does not hold yet."""
    data = (folder / name).read_bytes()
    start = data.index(b"TZif", 4)
    count = struct.unpack_from(">6l", data, start + 20)[3]
    last = struct.unpack_from(">q", data, start + 44 + 8 * (count - 1))[0] if count else 0
    if last <= found[0][0]:
        return []
    if last < END.timestamp():
        return [change for change in found if change[0] <= last]
    return [*found, (int(END.timestamp()), found[-1][1])]


def places(folder: Path, behavior: dict[str, tuple]) -> dict[str, list[str]]:
    names = {code: COUNTRIES.get(code, name) for code, name in rows(folder / "iso3166.tab")}
    own: dict[str, list[str]] = {}
    for code, _, name, *_ in rows(folder / "zone.tab"):
        own.setdefault(code, []).append(name)
    others = {code: name for name, codes in SAME_TIME.items() for code in codes.split()}
    found: dict[str, list[str]] = {name: [] for name in ZONES}
    for code, zones in own.items():
        offered = [name for name in zones if name in ZONES]
        if not offered:
            offered = [others.pop(code)]
            here = [changes(name) for name in zones]
            assert behavior[offered[0]] in here, f"{names[code]} does not have the time of {offered[0]}"
        for name in offered:
            found[name].append(names[code])
    assert not others, f"{others} have a zone of their own"
    for name, more in ZONES.items():
        found[name] += [place for place in more.split(", ") if place]
    return found


def arc_minutes(text: str) -> int:
    """Degrees, minutes and perhaps seconds without a space: `+5230` or `+0131721`."""
    digits = text[1:]
    seconds = digits[-2:] if len(digits) > 5 else "0"
    whole = digits.removesuffix(seconds) if len(digits) > 5 else digits
    found = int(whole[:-2]) * 60 + int(whole[-2:]) + (int(seconds) >= 30)
    return -found if text[0] == "-" else found


def coordinates(folder: Path) -> dict[str, tuple[int, int]]:
    """Where the city of each zone is, in minutes of arc to the north and to the east."""
    found = {}
    for _, where, name, *_ in rows(folder / "zone.tab"):
        north, east = re.fullmatch(r"([+-]\d+)([+-]\d+)", where).groups()
        found[name] = (arc_minutes(north), arc_minutes(east))
    return found


def moment(day: tuple[int, int, int, int]) -> str:
    return "Moment {{ month: {}, week: {}, weekday: {}, minute: {} }}".format(*day)


def table(folder: Path, behavior: dict[str, tuple]) -> str:
    rules: list[tuple] = []
    text = ""
    where = coordinates(folder)
    for name, words in sorted(places(folder, behavior).items(), key=lambda entry: (entry[0] != "UTC", entry[0])):
        standard, summer = rule(name, folder)
        if summer and summer not in rules:
            rules.append(summer)
        summer_text = f"Some(&RULES[{rules.index(summer)}])" if summer else "None"
        known = exceptions(name, folder, behavior[name])
        # UTC has no city.
        city = f"Some({where[name]})" if name != "UTC" else "None"
        text += (
            f'Zone {{ name: "{name}", places: "{", ".join(words)}", city_at: {city}, standard: {standard}, '
            f"summer: {summer_text}, exceptions: &{known} }},\n"
        )
    rules_text = "".join(
        f"Summer {{ offset: {offset}, start: {moment(start)}, end: {moment(end)} }},\n"
        for offset, start, end in rules
    )
    return (
        f"{HEADER}use crate::{{Moment, Summer, Zone}};\n\n"
        f"/// All zones, sorted by name after UTC.\npub static ZONES: [Zone; {len(ZONES)}] = [{text}];\n\n"
        f"static RULES: [Summer; {len(rules)}] = [{rules_text}];\n"
    )


def expected(behavior: dict[str, tuple]) -> str:
    groups: dict[tuple, list[str]] = {}
    for name in sorted(behavior):
        groups.setdefault(behavior[name], []).append(name)
    text = "".join(f"(&{names}, &{list(found)}),\n".replace("'", '"') for found, names in groups.items())
    return (
        f"{HEADER}/// Zones, their offset in minutes at first, and when it becomes another one.\n"
        "type Changes = (&'static [&'static str], &'static [(i64, i16)]);\n\n"
        f"pub const END: i64 = {int(END.timestamp())};\n\n"
        f"pub const CHANGES: &[Changes] = &[{text}];\n"
    )


def main() -> None:
    with tempfile.TemporaryDirectory() as temporary:
        zipfile.ZipFile(io.BytesIO(download())).extractall(temporary)
        folder = Path(temporary) / "tzdata" / "zoneinfo"
        version = (folder / "tzdata.zi").read_text(encoding="utf-8").splitlines()[0]
        assert version == f"# version {RELEASE}", version
        zoneinfo.reset_tzpath([str(folder)])
        behavior = {name: changes(name) for name in ZONES}
        for name in {row[2] for row in rows(folder / "zonenow.tab")}:
            if changes(name) not in behavior.values():
                sys.exit(f"No zone shows the time of {name}.")
        (SOURCE / "table.rs").write_text(table(folder, behavior), encoding="utf-8", newline="\n")
        (SOURCE / "changes.rs").write_text(expected(behavior), encoding="utf-8", newline="\n")
    subprocess.run([find_cargo(), "fmt", "--package", "evolos-zones"], cwd=ROOT, check=True)
    print(f"Wrote {len(ZONES)} zones from release {RELEASE}.")


if __name__ == "__main__":
    main()
