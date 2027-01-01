"""Offline checks for trusted build selection. Never execute the test binaries."""
import hashlib
import io
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

with patch.dict(os.environ, GITHUB_REPOSITORY="speargg/smooth", GITHUB_SHA="a"*40):
    import artifacts as ci


class ArtifactTests(unittest.TestCase):
    def setUp(self):
        self.run = dict(event="push", head_branch="main", path=".github/workflows/ci.yml",
                        repository=dict(full_name=ci.REPO), head_repository=dict(full_name=ci.REPO),
                        head_sha=ci.SHA, conclusion="success", status="completed", html_url="fixture")
        self.item = dict(name="smooth-x64", id=11, expired=False,
                         workflow_run=dict(head_branch="main", head_sha=ci.SHA, id=22))
        self.archive("smooth.exe")
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.addCleanup(os.chdir, Path.cwd())
        os.chdir(temp.name)
        mock = patch.object(ci, "api", side_effect=self.api)
        mock.start()
        self.addCleanup(mock.stop)

    def archive(self, *files):
        buf = io.BytesIO()
        with zipfile.ZipFile(buf, "w") as archive:
            for name in files:
                archive.writestr(name, b"fixture")
        self.data = buf.getvalue()
        self.item["digest"] = "sha256:" + hashlib.sha256(self.data).hexdigest()

    def api(self, path, binary=False):
        if path.startswith("actions/artifacts?"):
            return {"artifacts": [self.item]}
        if path == "actions/runs/22":
            return self.run
        self.assertEqual(path, "actions/artifacts/11/zip")
        self.assertTrue(binary)
        return self.data

    def promote(self):
        return ci.restore("smooth-x64", ["smooth.exe"], True)

    def test_exact_commit(self):
        self.assertTrue(self.promote())
        self.assertEqual(Path("verified/smooth.exe").read_bytes(), b"fixture")

    def test_reject_other_origins(self):
        for key, value in dict(event="pull_request", head_branch="fork",
                               path=".github/workflows/other.yml", head_sha="b"*40,
                               repository=dict(full_name="another/repo"),
                               head_repository=dict(full_name="fork/smooth"),
                               conclusion="failure", status="in_progress").items():
            with self.subTest(field=key), patch.dict(self.run, {key: value}):
                self.assertFalse(self.promote())
        for key, value in dict(expired=True, name="different").items():
            with self.subTest(field=key), patch.dict(self.item, {key: value}):
                self.assertFalse(self.promote())
        self.assertFalse(Path("verified").exists())

    def test_wrong_commit_cannot_promote(self):
        self.item["workflow_run"]["head_sha"] = self.run["head_sha"] = "b"*40
        self.assertFalse(self.promote())

    def test_tampering_and_path_traversal(self):
        self.data += b"modified"
        with self.assertRaisesRegex(ValueError, "SHA-256"):
            self.promote()
        self.archive("smooth.exe", "../injected.exe")
        with self.assertRaisesRegex(ValueError, "contents"):
            self.promote()
        self.assertFalse(Path("verified").exists())
        self.assertFalse(Path("injected.exe").exists())

    def test_sessions_only_matching_key(self):
        self.item["workflow_run"]["head_sha"] = self.run["head_sha"] = "b"*40
        self.item["name"] = "stash-good"
        files = ["session-tests.exe"]
        self.archive(*files)
        self.assertFalse(ci.restore("stash-other", files, False))
        self.assertTrue(ci.restore("stash-good", files, False))


if __name__ == "__main__":
    unittest.main()
