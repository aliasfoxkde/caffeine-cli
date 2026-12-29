import json
import os
import shutil
import subprocess
import tempfile
import threading
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
WRAPPER = ROOT / "bin" / "caffeine-amortyx"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, _format, *_args):
        pass

    def do_GET(self):
        if self.path == "/v1/status":
            body = json.dumps(
                {
                    "service": "fixture-router",
                    "asleep": False,
                    "auto_load": True,
                    "loaded": True,
                    "loading": False,
                }
            ).encode()
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
            return
        if self.path != "/v1/models":
            self.send_error(404)
            return
        body = json.dumps(
            {
                "object": "list",
                "data": [
                    {
                        "id": "fixture-model",
                        "available": True,
                        "servable": False,
                        "served": True,
                        "loaded": True,
                        "description": "loopback fixture",
                    }
                ],
            }
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        if self.path != "/v1/chat/completions":
            self.send_error(404)
            return
        length = int(self.headers.get("Content-Length", "0"))
        request = json.loads(self.rfile.read(length))
        if request.get("model") != "fixture-model" or request.get("stream") is not False:
            self.send_error(400)
            return
        body = json.dumps(
            {
                "model": "fixture-model",
                "choices": [
                    {"message": {"role": "assistant", "content": "OK"}, "finish_reason": "stop"}
                ],
            }
        ).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class CaffeineAmortyxWrapperTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        if not shutil.which("curl") or not shutil.which("jq"):
            raise unittest.SkipTest("caffeine-amortyx requires curl and jq")
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()
        cls.endpoint = f"http://127.0.0.1:{cls.server.server_port}"

    @classmethod
    def tearDownClass(cls):
        if hasattr(cls, "server"):
            cls.server.shutdown()
            cls.server.server_close()
            cls.thread.join(timeout=2)

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="caffeine-amortyx-")
        self.home = Path(self.temp.name)
        self.marker = self.home / "base-caffeine-called"
        self.fake_bin = self.home / "fake-bin"
        self.fake_bin.mkdir()
        fake_caffeine = self.fake_bin / "caffeine"
        fake_caffeine.write_text(f"#!/bin/sh\nprintf called > '{self.marker}'\n", encoding="utf-8")
        fake_caffeine.chmod(0o755)
        self.env = {
            **os.environ,
            "CAFFEINE_AMORTYX_HOME": str(self.home / "state"),
            "CAFFEINE_AMORTYX_FEDORA_URL": self.endpoint,
            "CAFFEINE_AMORTYX_T5500_URL": self.endpoint,
            "PATH": f"{self.fake_bin}{os.pathsep}{os.environ['PATH']}",
        }

    def tearDown(self):
        self.temp.cleanup()

    def run_wrapper(self, *args):
        return subprocess.run(
            [str(WRAPPER), *args],
            cwd=ROOT,
            env=self.env,
            text=True,
            capture_output=True,
            check=False,
        )

    def test_lists_selects_and_calls_model_without_base_caffeine(self):
        listed = self.run_wrapper("models", "fedora", "--json")
        self.assertEqual(listed.returncode, 0, listed.stderr)
        self.assertEqual(json.loads(listed.stdout)["data"][0]["id"], "fixture-model")

        selected = self.run_wrapper("select", "fedora", "fixture-model")
        self.assertEqual(selected.returncode, 0, selected.stderr)
        self.assertIn("Selected fixture-model on fedora", selected.stdout)

        status = self.run_wrapper("status", "--json")
        self.assertEqual(status.returncode, 0, status.stderr)
        status_json = json.loads(status.stdout)
        self.assertEqual(status_json["service"]["name"], "fixture-router")
        self.assertTrue(status_json["service"]["auto_load"])
        self.assertTrue(status_json["service"]["loaded"])
        self.assertFalse(status_json["model_state"]["servable"])
        self.assertTrue(status_json["model_state"]["served"])
        self.assertTrue(status_json["model_state"]["loaded"])

        text_status = self.run_wrapper("status")
        self.assertEqual(text_status.returncode, 0, text_status.stderr)
        self.assertIn("service=fixture-router", text_status.stdout)
        self.assertIn("service_asleep=false", text_status.stdout)
        self.assertIn("model_servable=false", text_status.stdout)
        self.assertIn("model_served=true", text_status.stdout)

        result = self.run_wrapper("ask", "--json", "Reply OK")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(
            json.loads(result.stdout),
            {"backend": "fedora", "model": "fixture-model", "content": "OK"},
        )
        self.assertFalse(self.marker.exists())
        self.assertEqual((self.home / "state" / "selection.json").stat().st_mode & 0o777, 0o600)

    def test_ask_rejects_prompts_over_64_kib_in_utf8_bytes(self):
        result = self.run_wrapper("ask", "é" * 32769)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Error[input_too_large]", result.stderr)
        self.assertFalse(self.marker.exists())

    def test_models_reports_each_backend_when_one_catalog_is_unavailable(self):
        self.env["CAFFEINE_AMORTYX_FEDORA_URL"] = "http://127.0.0.1:1"
        listed = self.run_wrapper("models", "--json")

        self.assertEqual(listed.returncode, 2)
        result = json.loads(listed.stdout)
        self.assertEqual([item["backend"] for item in result["backends"]], ["fedora", "t5500"])
        self.assertEqual(result["backends"][0]["error"]["code"], "backend_unreachable")
        self.assertTrue(result["backends"][1]["ok"])
        self.assertEqual(result["backends"][1]["catalog"]["data"][0]["id"], "fixture-model")
        self.assertFalse(self.marker.exists())


if __name__ == "__main__":
    unittest.main()
