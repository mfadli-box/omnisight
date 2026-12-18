"""Uji arsip dengan image lokal, volume sementara dan data sintetis saja."""
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZipFile
from xml.etree import ElementTree
import os
import secrets
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]


def docker(*args):
    return subprocess.check_output(["docker", *args], text=True).strip()


def port(container, number):
    return docker("port", container, f"{number}/tcp").rsplit(":", 1)[1]


def run():
    containers = []
    with TemporaryDirectory(dir=ROOT / "osc_docs/secrets", prefix="nax-test-") as directory:
        folder = Path(directory)
        try:
            def secret(name):
                value = secrets.token_hex(16)
                file = folder / name
                file.write_text(value)
                file.chmod(0o444)
                return value, ["-v", f"{file}:/run/secrets/{name}:ro"]

            password, dbfile = secret("db_password")
            _, adminfile = secret("admin")
            key, keyfile = secret("key")
            token, tokenfile = secret("token")
            db = docker("run", "--rm", "-d", "-p", "127.0.0.1::5432", *dbfile, *adminfile,
                        "-e", "POSTGRES_DB=omnisight", "-e", "POSTGRES_PASSWORD_FILE=/run/secrets/admin",
                        "nax-base:archive", "postgres")
            containers.append(db)
            storage = docker("run", "--rm", "-d", "-p", "127.0.0.1::9000", *keyfile, *tokenfile,
                             "-e", "RUSTFS_ACCESS_KEY_FILE=/run/secrets/key", "-e", "RUSTFS_SECRET_KEY_FILE=/run/secrets/token",
                             "-e", "RUSTFS_VOLUMES=/data", "-e", "RUSTFS_CONSOLE_ENABLE=false",
                             "--tmpfs", "/data:uid=10001,gid=10001", "omnisight-rest-osc_safe:latest")
            containers.append(storage)
            for _ in range(60):
                if all(subprocess.run(["docker", "exec", c, *cmd], stdout=subprocess.DEVNULL,
                                      stderr=subprocess.DEVNULL).returncode == 0 for c, cmd in [
                    (db, ["pg_isready", "-h", "127.0.0.1", "-d", "omnisight"]),
                    (storage, ["curl", "-fsS", "http://127.0.0.1:9000/health"])]):
                    break
                time.sleep(1)
            else:
                raise RuntimeError("Layanan uji tidak siap")
            docker("exec", db, "psql", "-X", "-v", "ON_ERROR_STOP=1", "-d", "omnisight", "-c",
                   "INSERT INTO dat_company(id,code,name) SELECT lpad(i::text,32,'0')::uuid,'QA'||i,'Uji'||i FROM generate_series(1,2) i")
            file = folder / "test.xlsx"
            env = dict(os.environ, NAX_TEST_DATABASE_URL=f"postgres://omnisight_user:{password}@127.0.0.1:{port(db,5432)}/omnisight",
                       NAX_TEST_ENDPOINT=f"http://127.0.0.1:{port(storage,9000)}", NAX_TEST_KEY=key,
                       NAX_TEST_SECRET=token, NAX_TEST_FILE=str(file))
            subprocess.run(["cargo", "test", "--offline", "--locked", "--lib", "blacklist_archive_round_trip",
                            "--", "--ignored"], cwd=ROOT / "osc_rest", env=env, check=True)
            with ZipFile(file) as book:
                strings = book.read("xl/sharedStrings.xml")
                assert b"192.0.2.9" not in strings and b"192.0.2.1" in strings and b"UNBAN" in strings
                sheet = ElementTree.fromstring(book.read("xl/worksheets/sheet1.xml"))
                assert len(sheet.findall(".//{*}row")) == 4 and not sheet.findall(".//{*}f")
            print("PASS Excel, isolasi perusahaan, retry RustFS, unduh, hapus, log sumber")
        finally:
            for container in containers:
                subprocess.run(["docker", "stop", container], stdout=subprocess.DEVNULL)


if __name__ == "__main__":
    run()
