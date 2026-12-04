"""Uji siklus stack CT01 pada Docker dan image khusus pengujian."""
import os
from pathlib import Path
import subprocess
import unittest

ROOT = Path(__file__).resolve().parents[2]


class StackDeployment(unittest.TestCase):
    def test_deploy_and_lifecycle(self):
        if os.environ.get('CT01_DISPOSABLE_DOCKER') != 'yes' or not os.environ.get('CT01_TEST_IMAGE'):
            self.skipTest('Siapkan Docker uji terisolasi dan CT01_TEST_IMAGE lokal yang terus berjalan')
        subprocess.run(['cargo', 'test', '--lib', '--offline', '--manifest-path', str(ROOT / 'osc_rest/Cargo.toml'),
                        'ct01_docker_lifecycle', '--', '--ignored', '--exact',
                        'infrastructure::docker::tests::ct01_docker_lifecycle'],
                       check=True, timeout=300)


if __name__ == '__main__':
    unittest.main()
