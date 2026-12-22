#!/usr/bin/env python3
"""Offline machine translation of catalog names (no web API, no data leaves
the runner).

    translate.py NAMES.tsv translations/es.tsv [--model-cache DIR]

    translate.py check OLD.tsv NEW.tsv

NAMES.tsv comes from `catalog-build names`. `human` rows (hand-written or
corrected) are never touched: not by a rerun, not by a glossary change, not
when their English source changes. Every other row is composed again on
each run: exercises from glossary-<lang>.tsv (`glossary`), foods segment
by segment from glossary-food-<lang>.tsv (`glossary` when it covers every
segment, `machine` otherwise). Food segments the glossary lacks go through
the Argos Translate en→es model (OPUS data, CTranslate2 runtime), or reuse
what an earlier run made of them. Rows whose id left the catalog are
dropped. `check` fails when NEW lost or changed a human row of OLD.

Dependencies: ctranslate2, sentencepiece.
"""

import argparse
import re
import shutil
import hashlib
import sys
import urllib.request
import zipfile
from pathlib import Path

MODELS = {
    "es": (
        "https://argos-net.com/v1/translate-en_es-1_0.argosmodel",
        "d698d0ef87ad70d5d184b7fa6965905bf4368f09a2bb9ffb165a79bac96af0c4",
    ),
}

HEADER = "# id\tEnglish source\ttranslation\torigin (machine | glossary | human)\n"


def model_dir(lang: str, cache: Path) -> Path:
    url, sha256 = MODELS[lang]
    cache.mkdir(parents=True, exist_ok=True)
    archive = cache / f"en_{lang}.argosmodel"
    if not archive.exists() or hashlib.sha256(archive.read_bytes()).hexdigest() != sha256:
        print(f"downloading {url}", file=sys.stderr)
        # The default Python-urllib agent is refused (403) by the model host.
        request = urllib.request.Request(url, headers={"User-Agent": "myos-catalog-build/1"})
        with urllib.request.urlopen(request) as response, archive.open("wb") as out:
            shutil.copyfileobj(response, out)
        digest = hashlib.sha256(archive.read_bytes()).hexdigest()
        if digest != sha256:
            sys.exit(f"{url} changed upstream (SHA-256 {digest}): review it and update the pin")
    target = cache / f"en_{lang}"
    if not (target / "model" / "model.bin").exists():
        with zipfile.ZipFile(archive) as zipped:
            zipped.extractall(cache)
    return target


def read_table(path: Path) -> dict:
    rows = {}
    if not path.exists():
        return rows
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line or line.startswith("#"):
            continue
        fields = line.split("\t")
        if len(fields) != 4 or fields[3] not in ("machine", "glossary", "human"):
            sys.exit(f"{path}:{number}: malformed row")
        rows[fields[0]] = fields
    return rows


def clean(text: str) -> str:
    text = " ".join(text.replace("\t", " ").split())
    return text[:1].upper() + text[1:]


def prepare(text: str) -> str:
    """Lowercase Title Case words (the model copies capitalised phrases as
    proper names); ALL-CAPS words (brands) stay."""
    return " ".join(
        word if (word.isupper() and len(word) > 1) else word.lower() for word in text.split()
    )


def load_glossary(path: Path) -> dict:
    """Phrase (tuple of words) → (role, spanish, gender)."""
    glossary = {}
    if not path.exists():
        return glossary
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line or line.startswith("#"):
            continue
        fields = line.split("\t")
        role, english = fields[0], fields[1]
        spanish = fields[2] if len(fields) > 2 else ""
        gender = fields[3] if len(fields) > 3 else ""
        if role not in ("move", "of", "mod", "pose", "gear", "skip") or (
            role == "move" and gender not in ("m", "f", "mp", "fp")
        ):
            sys.exit(f"{path}:{number}: malformed glossary row")
        glossary[tuple(english.split())] = (role, spanish, gender)
    return glossary


def inflect(adjective: str, gender: str) -> str:
    """Masculine singular adjective → the move's gender and number."""
    # Phrases and gerunds ("caminando") do not agree.
    if " " in adjective or adjective.endswith(("ando", "endo")):
        return adjective
    word = adjective
    if gender.startswith("f") and word.endswith("o"):
        word = word[:-1] + "a"
    if gender.endswith("p"):
        word += "s" if word[-1] in "aeiou" else "es"
    return word


def compose(name: str, glossary: dict) -> str | None:
    """Exercise name from glossary phrases, or None when the name is beyond
    the glossary (a wrong translation is worse than the English name): a
    word not covered, two exercises in one name unless joined by "and"
    ("Clean and Press"), or more than one target. Those names are written
    by hand (`human` rows)."""
    words = re.sub(r"[^a-z0-9 ]", " ", name.lower().replace("'", "")).split()
    joined = "and" in words
    moves, targets, mods, gear = [], [], [], []
    at = 0
    while at < len(words):
        for length in range(min(5, len(words) - at), 0, -1):
            entry = glossary.get(tuple(words[at : at + length]))
            if entry:
                role, spanish, gender = entry
                # Postures (seated, lying) describe the person: no agreement.
                if role == "pose":
                    role, gender = "mod", "pose"
                {"move": moves, "of": targets, "mod": mods, "gear": gear, "skip": []}[role].append(
                    (spanish, gender)
                )
                at += length
                break
        else:
            return None
    if not moves or (len(moves) > 1 and not joined) or len(targets) > 1:
        return None
    gender = moves[0][1]
    text = " y ".join(spanish for spanish, _ in moves)
    for spanish, _ in targets:
        text += " " + spanish
    # A modifier or equipment phrase the move already says ("Side Lateral
    # Raise", "Cable Crossover") is not repeated.
    for spanish, kind in mods:
        word = spanish if kind == "pose" else inflect(spanish, gender)
        if word not in text.split(" ") and f" {word}" not in text:
            text += " " + word
    # One equipment phrase per kind is enough ("con barra en banco" is fine).
    for spanish in dict.fromkeys(spanish for spanish, _ in gear):
        if spanish not in text:
            text += " " + spanish
    return text[:1].upper() + text[1:]


def translate(names: list, lang: str, cache: Path) -> list:
    import ctranslate2
    import sentencepiece

    directory = model_dir(lang, cache)
    tokenizer = sentencepiece.SentencePieceProcessor(model_file=str(directory / "sentencepiece.model"))
    translator = ctranslate2.Translator(str(directory / "model"), device="cpu", inter_threads=4)
    out = []
    batch = 64
    for start in range(0, len(names), batch):
        chunk = [prepare(name) for name in names[start : start + batch]]
        tokens = tokenizer.encode(chunk, out_type=str)
        results = translator.translate_batch(tokens, beam_size=4, max_decoding_length=96)
        out.extend(clean(tokenizer.decode(result.hypotheses[0])) for result in results)
        print(f"{min(start + batch, len(names))}/{len(names)}", file=sys.stderr)
    return out


FOOD_ROLES = ("noun", "adj", "fix", "drop", "pattern")


def load_food_glossary(path: Path) -> dict:
    """Food vocabulary: `role, english, spanish, gender` rows.

    noun: names what the segments after it describe and sets the agreement
    (gender m/f, plural mp/fp). adj: masculine singular form whose first
    word is inflected for the latest noun ("cocido a fuego lento" →
    "cocidas a fuego lento"). fix: never inflected ("sin sal", brands).
    drop: left out of the Spanish name. pattern: `english` is a regular
    expression for a whole segment, `spanish` its replacement (`\\1`…).
    Keys are lowercase; a key with ", " spans several segments."""
    glossary = {"phrases": {}, "patterns": []}
    if not path.exists():
        return glossary
    for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not line or line.startswith("#"):
            continue
        fields = line.split("\t")
        role = fields[0]
        english = fields[1].strip() if len(fields) > 1 else ""
        spanish = fields[2] if len(fields) > 2 else ""
        gender = fields[3] if len(fields) > 3 else ""
        if (
            role not in FOOD_ROLES
            or not english
            or len(fields) > 4
            or (role == "noun") != (gender in ("m", "f", "mp", "fp"))
            or (role != "drop" and not spanish)
        ):
            sys.exit(f"{path}:{number}: malformed glossary row")
        if role == "pattern":
            try:
                glossary["patterns"].append((re.compile(english, re.IGNORECASE), spanish))
            except re.error:
                sys.exit(f"{path}:{number}: bad pattern")
            continue
        key = english.lower()
        if key in glossary["phrases"]:
            sys.exit(f"{path}:{number}: {english} listed twice")
        glossary["phrases"][key] = (role, spanish, gender)
    return glossary


ACCENTED = str.maketrans("áéíóú", "aeiou")
ADVERBS = {"no", "muy", "más", "menos", "poco", "bien", "mal", "recién", "ligeramente", "parcialmente", "totalmente", "extra"}
INVARIABLE_LEADS = {"a", "al", "con", "de", "del", "en", "para", "por", "sin", "tipo", "estilo"}


def inflect_food(phrase: str, gender: str) -> str:
    """First word of a masculine singular adjective phrase → `gender`.
    Leading adverbs stay ("muy maduro" → "muy maduras"); a phrase that
    starts with a preposition does not agree at all."""
    lead, _, tail = phrase.partition(" ")
    if lead in INVARIABLE_LEADS:
        return phrase
    if lead in ADVERBS and tail:
        return f"{lead} {inflect_food(tail, gender)}"
    # "preendulzado, con frutos secos": the comma stays after the word.
    word, rest = lead.rstrip(","), tail
    if lead.endswith(","):
        rest = "," + (" " + tail if tail else "")
        return inflect_food(word, gender) + rest
    if gender.startswith("f"):
        if word.endswith("o"):
            word = word[:-1] + "a"
        elif word.endswith(("és", "án", "ón")) and word != "marrón":
            word = word[:-2] + word[-2].translate(ACCENTED) + word[-1] + "a"
    if gender.endswith("p"):
        if word[-1] in "aeiouáéó":
            word += "s"
        elif word.endswith("z"):
            word = word[:-1] + "ces"
        else:
            # The plural moves the stress off an accented last syllable
            # ("marrón" → "marrones").
            if len(word) > 1 and word[-2] in "áéíóú":
                word = word[:-2] + word[-2].translate(ACCENTED) + word[-1]
            word += "es"
    return f"{word} {rest}" if rest else word


def inflect_adjective(phrase: str, gender: str) -> str:
    """An adjective phrase, coordinated ones included: "escurrido y
    enjuagado" → "escurridas y enjuagadas". Coordinated words agree only
    when they end in -o ("americano o cheddar" → "americana o cheddar")."""
    parts = re.split(r" (y|o) ", phrase)
    out = [inflect_food(parts[0], gender)]
    for at in range(1, len(parts), 2):
        word = parts[at + 1]
        if word.split(" ")[0].endswith("o"):
            word = inflect_food(word, gender)
        out.append(f"{parts[at]} {word}")
    return " ".join(out)


def segments_of(name: str) -> list:
    """Comma-separated segments; commas inside balanced parentheses stay
    ("composite of trimmed retail cuts (leg, loin, and shoulder)")."""
    parts, depth, start = [], 0, 0
    for at, char in enumerate(name):
        if char == "(":
            depth += 1
        elif char == ")":
            depth = max(0, depth - 1)
        elif char == "," and depth == 0:
            parts.append(name[start:at])
            start = at + 1
    parts.append(name[start:])
    if depth:
        parts = name.split(",")
    return [segment.strip() for segment in parts if segment.strip()]


def is_brand(segment: str) -> bool:
    letters = [char for char in segment if char.isalpha()]
    return len(letters) > 1 and all(char.isupper() for char in letters)


def food_segment(segment: str, glossary: dict):
    """(role, spanish, gender) of one segment, or None. A trailing
    parenthetical is looked up on its own ("raw (Alaska Native)")."""
    key = " ".join(segment.lower().split())
    entry = glossary["phrases"].get(key)
    if entry:
        return entry
    for pattern, replacement in glossary["patterns"]:
        match = pattern.fullmatch(key)
        if match:
            # Spanish decimal comma ("3.25 %" → "3,25 %").
            return ("fix", re.sub(r"(\d)\.(\d)", r"\1,\2", match.expand(replacement)), "")
    found = re.fullmatch(r"(.*\S)\s*\(([^()]*)\)", key)
    if found:
        head = food_segment(found.group(1), glossary)
        note = food_segment(found.group(2), glossary)
        if head and note:
            role, spanish, gender = head
            if note[0] == "drop" or role == "drop":
                return head if note[0] == "drop" else ("fix", f"({note[1]})", "")
            return (role, f"{spanish} ({note[1]})", gender)
    return None


def compose_food(name: str, glossary: dict, machine: dict | None = None) -> tuple:
    """(Spanish name, every segment from the glossary?). Segments in
    capitals (brands) stay as written; the rest come from `machine`
    (segment → Spanish) when the glossary lacks them, or stay English."""
    machine = machine or {}
    segments = segments_of(name)
    parts, gender, covered = [], "m", True
    at = 0
    while at < len(segments):
        entry, length = None, 1
        # Longest run of segments listed together ("cheese, cottage").
        for span in range(min(4, len(segments) - at), 1, -1):
            key = ", ".join(" ".join(s.lower().split()) for s in segments[at : at + span])
            if key in glossary["phrases"]:
                entry, length = glossary["phrases"][key], span
                break
        if entry is None:
            entry = food_segment(segments[at], glossary)
        segment = segments[at]
        at += length
        if entry is None:
            if is_brand(segment):
                parts.append(segment)
            else:
                covered = False
                parts.append(machine.get(segment, segment))
            continue
        role, spanish, kind = entry
        if role == "drop":
            continue
        if role == "noun":
            gender = kind
        elif role == "adj":
            spanish = inflect_adjective(spanish, gender)
        if spanish in parts or (parts and spanish == f"({parts[-1].lower()})"):
            continue
        # A qualifier ("de mostaza") naming the food on its own: "Mostaza";
        # its gender comes from the first word's ending.
        if not parts and role != "noun" and spanish.startswith(("de ", "con ")):
            spanish = spanish.partition(" ")[2]
            head = spanish.split(" ")[0]
            gender = {"a": "f", "as": "fp", "os": "mp", "es": "mp"}.get(
                head[-2:] if head.endswith("s") else head[-1:], "m"
            )
        # "Cheese, cottage" with "cottage" = "queso cottage": one part.
        if parts and role == "noun" and spanish.startswith(parts[-1] + " "):
            parts[-1] = spanish
        else:
            parts.append(spanish)
    text = ", ".join(parts)
    return text[:1].upper() + text[1:], covered


def segment_memory(rows: dict, glossary: dict) -> dict:
    """English segment → Spanish, from earlier `machine` food rows whose
    segments line up one to one: the model already translated them, so a
    rerun reuses that output instead of translating again."""
    memory = {}
    for _, source, text, origin in rows.values():
        if origin != "machine":
            continue
        english, spanish = segments_of(source), segments_of(text)
        if len(english) != len(spanish):
            continue
        for segment, translated in zip(english, spanish):
            if food_segment(segment, glossary) is None and not is_brand(segment):
                memory.setdefault(segment, translated)
    return memory


def translate_foods(
    names: list, glossary: dict, lang: str, cache: Path, memory: dict | None = None
) -> list:
    """(Spanish name, origin) per name: `glossary` when every segment is
    covered, `machine` otherwise (each distinct uncovered segment goes
    through the model once, unless `memory` already has it)."""
    memory = dict(memory or {})
    unknown = sorted(
        {
            segment
            for name in names
            for segment in segments_of(name)
            if segment not in memory
            and not is_brand(segment)
            and food_segment(segment, glossary) is None
        }
    )
    machine = dict(zip(unknown, translate(unknown, lang, cache))) if unknown else {}
    # The model capitalises; keep the source segment's case (proper names
    # stay capitalised, descriptors do not).
    for segment, text in machine.items():
        if segment[:1].islower():
            machine[segment] = text[:1].lower() + text[1:]
    memory.update(machine)
    out = []
    for name in names:
        text, covered = compose_food(name, glossary, memory)
        out.append((text, "glossary" if covered else "machine"))
    print(f"{len(unknown)} distinct segments machine-translated", file=sys.stderr)
    return out


def check(old: dict, new: dict) -> list:
    """Human rows of `old` that `new` lost or changed (a row whose id left
    the catalog is not a loss): the merge guard of the workflow."""
    problems = []
    for identifier, row in old.items():
        if row[3] != "human":
            continue
        other = new.get(identifier)
        if other is None:
            continue
        if other != row:
            problems.append(f"{identifier}: {row[1]!r} human {row[2]!r} became {other[3]} {other[2]!r}")
    return problems


def write_table(path: Path, rows) -> None:
    ordered = sorted(rows, key=lambda row: (row[1].lower(), row[0]))
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("w", encoding="utf-8") as out:
        out.write(HEADER)
        for row in ordered:
            out.write("\t".join(row) + "\n")


def merge(current: dict, kinds: dict, existing: dict, glossary: dict, food_glossary: dict, translate_names):
    """New table rows: `human` rows as they are, exercises and foods
    composed again. `translate_names(sources) -> [(name, origin)]` covers
    the foods."""
    keep, todo = {}, []
    for identifier, source in current.items():
        row = existing.get(identifier)
        if row and row[3] == "human":
            # Never rewritten, not even when the English source changed
            # (the build then skips it until someone updates it).
            keep[identifier] = row
        elif kinds[identifier] == "exercise":
            # Exercises: glossary only (general machine translation mangles
            # gym jargon), recomputed every run so glossary fixes apply.
            name = compose(source, glossary)
            if name:
                keep[identifier] = [identifier, source, name, "glossary"]
        else:
            todo.append(identifier)
    # Foods: segment by segment, glossary first; recomputed every run so
    # glossary fixes apply (the model only sees what the glossary lacks).
    for identifier, (name, origin) in zip(todo, translate_names([current[i] for i in todo])):
        keep[identifier] = [identifier, current[identifier], name, origin]
    problems = check(existing, keep)
    if problems:
        sys.exit("human rows would change:\n" + "\n".join(problems))
    return keep


def main() -> None:
    if sys.argv[1:2] == ["check"]:
        # translate.py check OLD.tsv NEW.tsv: fails when NEW lost or changed
        # a human row of OLD.
        parser = argparse.ArgumentParser(prog="translate.py check")
        parser.add_argument("old", type=Path)
        parser.add_argument("new", type=Path)
        args = parser.parse_args(sys.argv[2:])
        problems = check(read_table(args.old), read_table(args.new))
        if problems:
            sys.exit("human rows changed:\n" + "\n".join(problems))
        return

    parser = argparse.ArgumentParser()
    parser.add_argument("names", type=Path)
    parser.add_argument("table", type=Path)
    parser.add_argument("--model-cache", type=Path, default=Path.home() / ".cache" / "myos-mt")
    args = parser.parse_args()

    lang = args.table.stem
    if lang not in MODELS:
        sys.exit(f"no model for {lang}")
    existing = read_table(args.table)
    glossary = load_glossary(args.table.with_name(f"glossary-{lang}.tsv"))
    food_glossary = load_food_glossary(args.table.with_name(f"glossary-food-{lang}.tsv"))
    current, kinds = {}, {}
    for line in args.names.read_text(encoding="utf-8").splitlines():
        identifier, kind, source = line.split("\t")
        current[identifier] = source
        kinds[identifier] = kind

    memory = segment_memory(existing, food_glossary)
    keep = merge(
        current,
        kinds,
        existing,
        glossary,
        food_glossary,
        lambda names: translate_foods(names, food_glossary, lang, args.model_cache, memory),
    )
    write_table(args.table, keep.values())
    origins = {}
    for row in keep.values():
        origins[row[3]] = origins.get(row[3], 0) + 1
    stale = [row[0] for row in keep.values() if row[3] == "human" and row[1] != current[row[0]]]
    dropped = len(set(existing) - set(current))
    exercises = sum(1 for kind in kinds.values() if kind == "exercise")
    print(
        f"{lang}: {origins} ({exercises} exercises), {dropped} dropped, "
        f"{len(stale)} human rows with a changed English source: {stale[:20]}",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()
