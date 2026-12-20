import json
from pathlib import Path
import runpy
import subprocess
import sys
import unittest

PACKAGE = Path(sys.argv.pop(1))
PILOT = runpy.run_path(str(PACKAGE / "share/repldelta-python/pilot.py"))
PROFILE = json.loads((PACKAGE / "share/repldelta-python/profile.json").read_text())


class PilotTests(unittest.TestCase):
    def test_command_and_profile_overrides_are_rejected(self):
        for arguments in (["/bin/true"], ["--profile", "mutable.json"], ["--time", "0"]):
            with self.subTest(arguments=arguments):
                result = subprocess.run(
                    [PACKAGE / "bin/repldelta-python-pilot", *arguments],
                    check=False,
                    capture_output=True,
                )
                self.assertEqual(result.returncode, 2)
                self.assertTrue(result.stderr.startswith(b"usage:"))

    def test_packaged_limits_are_finite(self):
        self.assertEqual(PROFILE["limits"], {
            "cpuSeconds": "0.5",
            "wallSeconds": "2",
            "memoryKiB": 131072,
            "processes": 1,
            "openFiles": 32,
            "fileKiB": 64,
            "streamBytes": 65536,
            "scratchBytes": 0,
        })

    def test_program_outcomes_and_controller_errors_are_distinct(self):
        interpret = PILOT["interpret"]
        failure = PILOT["InfrastructureFailure"]
        base = {"time": "0.020", "time-wall": "0.030", "cg-mem": "2048"}
        memory = {"oom": "0", "oom_kill": "0"}
        for status, result, sizes, expected in (
            ({"exitcode": "0"}, 0, (8, 0), "ok"),
            ({"status": "RE", "exitcode": "1"}, 1, (0, 32), "program-error"),
            ({"status": "TO"}, 1, (0, 0), "timeout"),
            ({"status": "RE", "exitcode": "1"}, 1, (65536, 0), "output-limit"),
        ):
            with self.subTest(expected=expected):
                record = interpret(result, {**base, **status}, sizes, 65536, memory)
                self.assertEqual(record["verdict"], expected)

        for metadata, result in (
            ({"status": "XX"}, 2),
            ({**base, "status": "RE", "exitcode": "127"}, 1),
            ({**base, "time": "nan", "exitcode": "0"}, 0),
        ):
            with self.subTest(metadata=metadata), self.assertRaises(failure):
                interpret(result, metadata, (65536, 0), 65536, memory)

        with self.assertRaises(KeyError):
            interpret(0, {"exitcode": "0"}, (0, 0), 65536, memory)

        with self.assertRaises(failure):
            interpret(1, {**base, "status": "SG"}, (0, 0), 65536, {"oom": "0", "oom_kill": "1"})


if __name__ == "__main__":
    unittest.main()
