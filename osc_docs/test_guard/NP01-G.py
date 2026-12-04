"""Uji input berbahaya dan kebijakan TLS terhadap generator Rust NP01."""
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / "osc_rest/src/domain/network/nginx_manager.rs"

HARNESS = r'''
#[path = "SOURCE_PATH"] mod nginx_manager;
use nginx_manager::Vhost;
use std::{collections::HashSet, path::Path};

fn render(domain: &str, scheme: &str, host: &str, port: u16, hsts: bool) -> std::io::Result<String> {
    Vhost { domain, scheme, host, port, redirect: true, hsts,
            websocket: false, block_exploits: true }
        .render(&HashSet::from(["app.internal:8080".to_string()]), Path::new("/certs"))
}

#[test]
fn injection_is_rejected_even_for_approved_upstream() {
    for domain in ["app.test; ssl_protocols TLSv1;", "app.test\nssl_verify_client off;", "../app.test", "app.test{", "app.test\\evil"] {
        assert!(render(domain, "http", "app.internal", 8080, true).is_err(), "{domain}");
    }
    for host in ["app.internal;return 200", "app.internal\ninclude evil", "../app.internal"] {
        assert!(render("app.test", "http", host, 8080, true).is_err(), "{host}");
    }
    assert!(render("app.test", "http;ssl_verify_client off", "app.internal", 8080, true).is_err());
    assert!(render("app.test", "http", "app.internal", 8081, true).is_err());
}

#[test]
fn hsts_only_on_tls_and_upstream_cannot_override_it() {
    let config = render("app.test", "http", "app.internal", 8080, true).unwrap();
    let (http, tls) = config.split_once("server {\n    listen 443 ssl;").unwrap();
    assert!(!http.contains("add_header Strict-Transport-Security"));
    assert!(tls.contains("add_header Strict-Transport-Security \"max-age=31536000\" always;"));
    assert!(tls.contains("proxy_hide_header Strict-Transport-Security;"));
    assert!(tls.contains("ssl_protocols TLSv1.3;"));
    let disabled = render("app.test", "http", "app.internal", 8080, false).unwrap();
    assert!(!disabled.contains("add_header Strict-Transport-Security"));
}
'''


class NP01Guard(unittest.TestCase):
    def test_generator_security(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory) / "guard.rs"
            binary = Path(directory) / "guard"
            source.write_text(HARNESS.replace("SOURCE_PATH", str(SOURCE)), encoding="utf-8")
            compile_result = subprocess.run(["rustc", "--edition=2021", "--test", str(source), "-o", str(binary)],
                                            text=True, capture_output=True, timeout=120, check=False)
            self.assertEqual(compile_result.returncode, 0, compile_result.stderr)
            result = subprocess.run([str(binary)], text=True, capture_output=True, timeout=30, check=False)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("2 passed; 0 failed", result.stdout)


if __name__ == "__main__":
    unittest.main()
