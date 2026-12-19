"""Kemas pengujian A3.7 Windows x64 bersama berkas asli A3.6."""
from hashlib import sha256
from pathlib import Path
import os
import subprocess
import sys
import tempfile
from zipfile import ZipFile, ZIP_DEFLATED

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
PACKAGE = ROOT / 'osc_site/installers/NorthAxisAgent-A3.6-Setup-Windows-x64.zip'


def build(target):
    if sha256(PACKAGE.read_bytes()).hexdigest() != '426ec607a6261750a681a0cb7fb568d523c13e9e00915f81db4f3c1b11b908ce':
        raise ValueError('ZIP A3.6 berbeda')
    with ZipFile(PACKAGE) as package:
        items = {name: package.read(name) for name in ('Setup-Agent.ps1', 'nax-agent.exe')}
    for name in ('Test-OfflineService.ps1', 'QA-A3.7.md', 'A3.7.md', 'Test-InstalledAgent.ps1'):
        items[name] = (HERE / name).read_bytes()
    with tempfile.TemporaryDirectory() as folder:
        binary = Path(folder) / 'NorthAxis-Transport-QA.exe'
        subprocess.run(['go', 'test', '-c', '-trimpath', '-ldflags=-s -w', '-o', binary,
                        './internal/transport'], cwd=ROOT / 'osc_auto',
                       env=dict(os.environ, GOOS='windows', GOARCH='amd64', CGO_ENABLED='0'), check=True)
        items[binary.name] = binary.read_bytes()
    items['SHA256SUMS.txt'] = ''.join(f'{sha256(data).hexdigest()}  {name}\r\n'
                                       for name, data in items.items()).encode()
    with ZipFile(target, 'x', compression=ZIP_DEFLATED) as bundle:
        for name, data in items.items():
            bundle.writestr(name, data)
    with ZipFile(target) as check:
        if any(check.read(name) != data for name, data in items.items()):
            raise ValueError('Isi ZIP uji berbeda')
    print(sha256(target.read_bytes()).hexdigest(), target.name)


if __name__ == '__main__':
    build(Path(sys.argv[1]))
