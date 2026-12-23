"""Tests the livestream script (#467) against a stub server."""

import json
import pathlib
import subprocess
import sys
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

ASSETS = pathlib.Path(__file__).parents[1] / "frontend/src/public/assets"
SCRIPT = ASSETS / "livestream/cup_livestream.py"
sys.dont_write_bytecode = True  # Keep __pycache__ out of the shipped assets.
sys.path.insert(0, str(SCRIPT.parent))

import cup_livestream  # noqa: E402


def rider(firstname, lastname, club="RSV Beispiel", replacement=False):
    return {
        "firstname": firstname,
        "lastname": lastname,
        "club_name": club,
        "is_replacement": replacement,
    }


def act(id, **fields):
    return {
        "id": id,
        "name": "Sternenstaub",
        "group_name": None,
        "act_type": "single",
        "participants": [rider("Max", "Müller")],
        "min_age": 11.0,
        "under_age": 13.0,
    } | fields


def timeplan(*slots):
    """A start block of `(status, act id or None)`; `F` marks a final slot.
    Acts start with number 7, final slots with 30."""
    built = [
        {"Finalist": {"status": status, "act": id and {"id": id}, "start_number": 30}}
        if final
        else {"Act": {"status": status, "id": id, "start_number": 7}}
        for status, id, final in ((*s, False)[:3] for s in slots)
    ]
    return {
        "items": [
            {"timeplan_entry": {"Custom": {"label": "Pause"}}},
            {"timeplan_entry": {"Acts": {"slots": [{"Break": {}}, *built]}}},
        ]
    }


class Stub(BaseHTTPRequestHandler):
    def do_GET(self):
        status, body = self.server.responses[self.path]
        self.send_response(status)
        self.end_headers()
        self.wfile.write(json.dumps(body).encode())

    def log_message(self, *args):
        pass


class LivestreamTest(unittest.TestCase):
    def setUp(self):
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), Stub)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.url = f"http://127.0.0.1:{self.server.server_port}"
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.out = pathlib.Path(directory.name)

    def serve(self, plan, acts=(), status=200):
        self.server.responses = {
            "/api/query/predict_timeplan?public=true": (status, plan),
            "/api/query/startlist": (status, list(acts)),
        }

    def cycle(self):
        cup_livestream.cycle(self.url, str(self.out))

    def files(self):
        return [(self.out / n).read_bytes().decode() for n in cup_livestream.FILES]

    def error(self):
        return (self.out / "error.txt").read_text(encoding="utf-8")

    def show(self, shown):
        self.serve(timeplan(("Started", shown["id"])), [shown])
        self.cycle()
        self.assertEqual(self.error(), "")
        return self.files()

    def test_single(self):
        self.assertEqual(
            self.show(act("a")),
            ["Max Müller", "Sternenstaub", "RSV Beispiel", "U13", "7"],
        )

    def test_pair_of_two_clubs_without_upper_age_limit_and_program_name(self):
        pair = act(
            "a",
            name="",
            act_type="pair",
            min_age=15.0,
            under_age=None,
            participants=[rider("Max", "Müller"), rider("Erika", "Muster", "EV Muster")],
        )
        self.assertEqual(
            self.show(pair),
            ["Max Müller und Erika Muster", "", "RSV Beispiel / EV Muster", "15+", "7"],
        )

    def test_group_shows_its_name_and_leaves_replacements_out(self):
        group = act(
            "a",
            act_type="group_small",
            group_name="Die Räder",
            participants=[
                rider("Max", "Müller"),
                rider("Erika", "Muster"),
                rider("Ersatz", "Muster", "EV Muster", replacement=True),
            ],
        )
        self.assertEqual(
            self.show(group),
            ["Die Räder", "Sternenstaub", "RSV Beispiel", "U13", "7"],
        )

    def test_the_act_placed_in_a_final_slot(self):
        self.serve(timeplan(("Ended", "a"), ("Started", "a", True)), [act("a")])
        self.cycle()
        self.assertEqual(self.files()[0], "Max Müller")
        # The final's number, not the Vorlauf's.
        self.assertEqual(self.files()[4], "30")

    def test_between_acts_the_last_one_stays(self):
        shown = self.show(act("a"))
        for plan in (
            timeplan(("Ended", "a"), ("Planned", "b")),
            timeplan(("Ended", "a"), ("Started", None, True)),
        ):
            self.serve(plan)
            self.cycle()
            self.assertEqual(self.files(), shown)

    def test_blank_before_the_first_start_and_after_the_end(self):
        for plan in (
            timeplan(("Planned", "a"), ("Planned", None, True)),
            timeplan(("Ended", "a"), ("Ended", None, True)),
        ):
            self.show(act("a"))
            self.serve(plan)
            self.cycle()
            self.assertEqual(self.files(), [""] * 5)

    def assert_kept_with_error(self, expected, shown):
        self.cycle()
        self.assertEqual(self.files(), shown)
        self.assertIn(expected, self.error())

    def test_unpublished_start_list_keeps_the_files_until_healthy(self):
        shown = self.show(act("a"))
        self.serve({"message": "Forbidden"}, status=403)
        self.assert_kept_with_error("403", shown)
        self.assertFalse(self.error().endswith("\n"))
        self.show(act("a"))

    def test_api_down_keeps_the_files(self):
        shown = self.show(act("a"))
        self.server.shutdown()
        self.server.server_close()
        self.assert_kept_with_error("URLError", shown)

    def test_an_act_missing_from_the_start_list_keeps_the_files(self):
        shown = self.show(act("a"))
        self.serve(timeplan(("Started", "b")))
        self.assert_kept_with_error("KeyError", shown)

    def test_version(self):
        self.assertEqual(cup_livestream.VERSION, "1.0.0")
        result = subprocess.run(
            [sys.executable, "-B", str(SCRIPT), "--version"],
            capture_output=True,
            text=True,
            check=True,
        )
        self.assertEqual(result.stdout.strip(), "1.0.0")


if __name__ == "__main__":
    unittest.main()
