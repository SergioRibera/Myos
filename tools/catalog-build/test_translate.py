"""Tests of the glossary side of translate.py (no model needed):
python3 -m unittest tools/catalog-build/test_translate.py"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent))
import translate  # noqa: E402

HERE = Path(__file__).parent / "translations"


class Glossary(unittest.TestCase):
    exercises = translate.load_glossary(HERE / "glossary-es.tsv")
    foods = translate.load_food_glossary(HERE / "glossary-food-es.tsv")

    def test_exercises_compose_with_agreement(self):
        cases = {
            "Incline Dumbbell Press": "Press inclinado con mancuernas",
            "Dumbbell Lunges": "Zancadas con mancuernas",
            "Seated Cable Rows": "Remo sentado en polea",
            "Smith Machine Bench Press": "Press de banca en máquina Smith",
            "Lying Triceps Extension": "Extensión de tríceps acostado",
            "Barbell Walking Lunge": "Zancada caminando con barra",
            "Seated Side Lateral Raise": "Elevación lateral sentado",
            "Cable Crossover": "Cruce en polea",
            "Clean and Press": "Cargada y press",
            "Front Raise And Pullover": "Elevación frontal y pullover",
            "Band Assisted Pull-Up": "Dominada con banda de asistencia",
            "Front Squats": "Sentadillas frontales",
        }
        for english, spanish in cases.items():
            self.assertEqual(translate.compose(english, self.exercises), spanish)

    def test_uncovered_words_keep_the_english_name(self):
        self.assertIsNone(translate.compose("Zottman Frankenstein Walk", self.exercises))

    def test_names_beyond_the_glossary_are_left_to_curation(self):
        # Two exercises without "and", or two targets.
        for english in ("Clean Deadlift", "Jerk Dip Squat", "Calf-Machine Shoulder Shrug"):
            self.assertIsNone(translate.compose(english, self.exercises), english)

    def test_food_qualifiers_agree_with_the_latest_noun(self):
        cases = {
            "Beef, ground, raw": "Carne de res, molida, cruda",
            "Apples, raw, with skin": "Manzanas, crudas, con piel",
            "Beans, black, mature seeds, cooked, boiled, with salt": (
                "Frijoles, negros, granos maduros, cocidos, hervidos, con sal"
            ),
            "Chicken, broilers or fryers, breast, meat only, cooked, roasted": (
                "Pollo, de engorde, pechuga, solo carne, cocida, asada al horno"
            ),
            "Beverages, coffee, brewed": "Bebidas, café, preparado",
            "Potatoes, french fried, frozen": "Papas, fritas en bastones, congeladas",
        }
        for english, spanish in cases.items():
            self.assertEqual(translate.compose_food(english, self.foods), (spanish, True), english)

    def test_food_brands_and_known_parentheticals(self):
        self.assertEqual(
            translate.compose_food("Cereals, QUAKER, dry", self.foods), ("Cereales, QUAKER, secos", True)
        )
        self.assertEqual(
            translate.compose_food("Fish, salmon, chum, raw (Alaska Native)", self.foods)[0],
            "Pescado, salmón, keta, crudo (comida tradicional de Alaska)",
        )
        # USDA bookkeeping in parentheses is left out.
        self.assertEqual(
            translate.compose_food(
                "Beef, ground, raw (Includes foods for USDA's Food Distribution Program)", self.foods
            )[0],
            "Carne de res, molida, cruda",
        )

    def test_food_units_and_proof_are_converted(self):
        for english, spanish in {
            "Alcoholic beverage, distilled, gin, 90 proof": "Bebida alcohólica, destilada, ginebra, 45 % vol.",
            "Beef, short loin, t-bone steak, separable lean only, trimmed to 1/8\" fat, choice, raw": (
                "Carne de res, lomo corto, bistec T-bone, solo magro, con 3 mm de grasa, grado Choice, crudo"
            ),
        }.items():
            self.assertEqual(translate.compose_food(english, self.foods)[0], spanish, english)

    def test_uncovered_food_segments_fall_back_and_mark_machine(self):
        name, covered = translate.compose_food("Beef, Zorblax style, raw", self.foods, {"Zorblax style": "estilo Zorblax"})
        self.assertEqual((name, covered), ("Carne de res, estilo Zorblax, cruda", False))
        names = ["Beef, ground, raw", "Cereals, QUAKER, dry"]
        self.assertEqual(
            translate.translate_foods(names, self.foods, "es", Path("/nonexistent")),
            [("Carne de res, molida, cruda", "glossary"), ("Cereales, QUAKER, secos", "glossary")],
        )

    def test_segments_keep_commas_inside_parentheses(self):
        self.assertEqual(
            translate.segments_of("Lamb, composite of trimmed retail cuts (leg, loin, and shoulder), raw"),
            ["Lamb", "composite of trimmed retail cuts (leg, loin, and shoulder)", "raw"],
        )
        # Unbalanced parentheses: plain split.
        self.assertEqual(translate.segments_of("Turkey, deli meat (96%fat free, raw"), ["Turkey", "deli meat (96%fat free", "raw"])

    def test_inflection(self):
        cases = [
            ("cocido", "f", "cocida"),
            ("cocido", "mp", "cocidos"),
            ("frito en sartén", "fp", "fritas en sartén"),
            ("marrón", "fp", "marrones"),
            ("dulce", "fp", "dulces"),
            ("integral", "mp", "integrales"),
            ("inglés", "f", "inglesa"),
            ("común", "mp", "comunes"),
            ("feliz", "fp", "felices"),
            ("muy maduro", "mp", "muy maduros"),
            ("con sal", "f", "con sal"),
        ]
        for word, gender, expected in cases:
            self.assertEqual(translate.inflect_food(word, gender), expected, (word, gender))

    def test_coordinated_adjectives_agree(self):
        self.assertEqual(translate.inflect_adjective("escurrido y enjuagado", "mp"), "escurridos y enjuagados")
        self.assertEqual(translate.inflect_adjective("americano o cheddar", "f"), "americana o cheddar")

    def test_a_noun_restating_the_head_replaces_it(self):
        self.assertEqual(translate.compose_food("Cheese, cottage, lowfat", self.foods)[0], "Queso cottage, bajo en grasa")

    def test_a_qualifier_heading_the_name_becomes_the_food(self):
        self.assertEqual(translate.compose_food("Mustard, prepared, yellow", self.foods)[0], "Mostaza, preparada, amarilla")
        self.assertEqual(translate.inflect_food("preendulzado, con frutos secos", "mp"), "preendulzados, con frutos secos")

    def test_machine_segments_are_remembered(self):
        rows = {
            "a": ["a", "Beef, Zorblax style, raw", "Carne de res, estilo Zorblax, cruda", "machine"],
            # Segments that do not line up teach nothing.
            "b": ["b", "Beef, Quux, raw", "Carne de res, cruda", "machine"],
            "c": ["c", "Beef, Frob, raw", "Carne de res, frob, cruda", "human"],
        }
        self.assertEqual(translate.segment_memory(rows, self.foods), {"Zorblax style": "estilo Zorblax"})


class NoClobber(unittest.TestCase):
    foods = translate.load_food_glossary(HERE / "glossary-food-es.tsv")
    exercises = translate.load_glossary(HERE / "glossary-es.tsv")

    def merge(self, existing):
        current = {"h": "Beef, ground, raw", "g": "Apples, raw", "e": "Incline Dumbbell Press"}
        kinds = {"h": "food", "g": "food", "e": "exercise"}
        return translate.merge(
            current,
            kinds,
            existing,
            self.exercises,
            self.foods,
            lambda names: translate.translate_foods(names, self.foods, "es", Path("/nonexistent")),
        )

    def test_human_rows_survive_reruns(self):
        human = ["h", "Beef, ground, raw", "Carne molida de res", "human"]
        # Older machine output for the other rows: recomputed.
        existing = {
            "h": human,
            "g": ["g", "Apples, raw", "Manzanas, crudo", "machine"],
            "e": ["e", "Incline Dumbbell Press", "Prensa", "machine"],
        }
        rows = self.merge(existing)
        self.assertEqual(rows["h"], human)
        self.assertEqual(rows["g"], ["g", "Apples, raw", "Manzanas, crudas", "glossary"])
        self.assertEqual(rows["e"][2:], ["Press inclinado con mancuernas", "glossary"])

    def test_human_rows_survive_a_changed_source(self):
        human = ["h", "Beef, minced, raw", "Carne molida de res", "human"]
        self.assertEqual(self.merge({"h": human})["h"], human)

    def test_check_reports_lost_or_rewritten_human_rows(self):
        old = {
            "a": ["a", "Gin", "Ginebra", "human"],
            "b": ["b", "Rum", "Ron", "human"],
            "c": ["c", "Vodka", "Vodka", "machine"],
            "d": ["d", "Whiskey", "Whisky", "human"],
        }
        new = {
            "a": ["a", "Gin", "Principio", "machine"],
            "c": ["c", "Vodka", "Vodka, bebida", "machine"],
            "d": ["d", "Whiskey", "Whisky", "human"],
        }
        problems = translate.check(old, new)
        self.assertEqual(len(problems), 1)
        self.assertIn("Principio", problems[0])
        # A row whose id left the catalog ("b") is not a loss; machine rows
        # may change.
        self.assertEqual(translate.check(old, old), [])


if __name__ == "__main__":
    unittest.main()
