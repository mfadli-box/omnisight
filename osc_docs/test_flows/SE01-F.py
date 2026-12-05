"""Pemeriksaan rekaman bastion; uji unit tidak menggantikan sesi SSH ujung-ke-ujung."""
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]


class BastionRecording(unittest.TestCase):
    def test_recording_preserves_bytes_and_authenticates_order(self):
        result = subprocess.run(
            ['cargo', 'test', '--offline', '--lib',
             'domain::pam::bastion_handler::tests::replay_authenticates_frame_order_and_direction_without_losing_bytes',
             '--', '--exact'], cwd=ROOT / 'osc_rest', capture_output=True, text=True, timeout=180)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn('1 passed', result.stdout)


if __name__ == '__main__':
    unittest.main()
