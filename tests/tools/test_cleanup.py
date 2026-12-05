"""Test phần dọn dẹp của bộ đo T7: bị kill giữa chừng (tắt máy, đăng xuất) vẫn trả extension về như cũ.

Chạy: python3 -m unittest discover -s tests/tools
"""
import os
import signal
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools" / "perf"))

import baseline  # noqa: E402
from session import extension_lists  # noqa: E402

UUID = "nusa-island@nhatnam201104.github.io"
OTHER = "dash-to-dock@micxgx.gmail.com"


class ExtensionListsTest(unittest.TestCase):
    def test_enable_moves_uuid_from_disabled_to_enabled(self) -> None:
        enabled, disabled = extension_lists([OTHER], ["ubuntu-dock@ubuntu.com", UUID], UUID, on=True)
        self.assertEqual(enabled, [OTHER, UUID])
        self.assertEqual(disabled, ["ubuntu-dock@ubuntu.com"])

    def test_disable_moves_uuid_from_enabled_to_disabled(self) -> None:
        enabled, disabled = extension_lists([OTHER, UUID], [], UUID, on=False)
        self.assertEqual(enabled, [OTHER])
        self.assertEqual(disabled, [UUID])

    def test_enable_is_idempotent(self) -> None:
        enabled, disabled = extension_lists([UUID], [], UUID, on=True)
        self.assertEqual(enabled, [UUID])
        self.assertEqual(disabled, [])

    def test_inputs_are_not_mutated(self) -> None:
        enabled, disabled = [OTHER], [UUID]
        extension_lists(enabled, disabled, UUID, on=True)
        self.assertEqual(enabled, [OTHER])
        self.assertEqual(disabled, [UUID])


class ExitOnSignalsTest(unittest.TestCase):
    def setUp(self) -> None:
        self._saved = {s: signal.getsignal(s) for s in baseline.CLEANUP_SIGNALS}

    def tearDown(self) -> None:
        for sig, handler in self._saved.items():
            signal.signal(sig, handler)

    def test_sigterm_raises_system_exit_so_finally_blocks_run(self) -> None:
        baseline.exit_on_signals()
        ran_finally = False
        with self.assertRaises(SystemExit) as ctx:
            try:
                os.kill(os.getpid(), signal.SIGTERM)
            finally:
                ran_finally = True
        self.assertTrue(ran_finally)
        self.assertEqual(ctx.exception.code, 128 + signal.SIGTERM)

    def test_sighup_is_handled(self) -> None:
        baseline.exit_on_signals()
        with self.assertRaises(SystemExit) as ctx:
            os.kill(os.getpid(), signal.SIGHUP)
        self.assertEqual(ctx.exception.code, 128 + signal.SIGHUP)


if __name__ == "__main__":
    unittest.main()
