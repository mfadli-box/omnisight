"""Buat paket x64 dari dua biner yang sudah dibangun dan diperiksa."""
from hashlib import sha256
from pathlib import Path
from sys import argv
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

root = Path(__file__).resolve().parent
output = root.parents[1] / "osc_site/installers"
output.mkdir(exist_ok=True)
_, windows, linux = argv
for platform, source, binary, setup, newline in [
    ("Windows", windows, "nax-agent.exe", "Setup-Agent.ps1", "\r\n"),
    ("Linux", linux, "osc-agent", "setup-agent.sh", "\n"),
]:
    data = {binary: Path(source).read_bytes()}
    for name in (setup, "README.md"):
        data[name] = (root / platform.lower() / name).read_text().replace("\n", newline).encode()
    if sha256(data[binary]).hexdigest().encode() not in data[setup].lower():
        raise ValueError(f"Hash {binary} tidak sesuai installer")
    data["SHA256SUMS.txt"] = "".join(
        f"{sha256(body).hexdigest()}  {name}{newline}" for name, body in data.items()
    ).encode()
    target = output / f"NorthAxisAgent-A3.6-Setup-{platform}-x64.zip"
    with ZipFile(target, "w") as archive:
        for name, body in data.items():
            entry = ZipInfo(name, (2026, 12, 19, 0, 0, 0))
            entry.create_system = 3
            entry.external_attr = (0o100755 if name in (setup, binary) else 0o100644) << 16
            archive.writestr(entry, body, compress_type=ZIP_DEFLATED)
    print(sha256(target.read_bytes()).hexdigest(), target.name)
