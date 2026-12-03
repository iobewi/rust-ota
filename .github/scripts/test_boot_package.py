#!/usr/bin/env python3
"""Exercise the actual ESP-IDF generator and the packaged selector record."""
from pathlib import Path
import subprocess
import tempfile
import unittest

from boot_package import ROOT, bootdata_record, generator, resolve


class BootPackageTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tool = generator()

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.work = Path(self.temp.name)

    def resolve(self, text):
        source = self.work / "in.csv"
        source.write_text(text)
        return resolve(self.tool, source, self.work / "table.bin", self.work / "resolved.csv", 0x8000, "4MB")

    def test_application_counts_and_layouts(self):
        app_rows = (ROOT / "examples/bootloader/partitions/multi.csv").read_text().splitlines()[3:]
        for count in (1, 2, 3, 5):
            with self.subTest(count=count):
                rows = self.resolve("bootdata,data,0x42,,4K,\nconfig,data,0x40,,128K,\n" + "\n".join(app_rows[:count]))
                apps = {name: at for name, (kind, at, _) in rows.items() if kind == "app"}
                self.assertEqual(len(apps), count)
                self.assertEqual(apps["alpha"], 0x40000)
                self.assertEqual(rows["bootdata"], ("data", 0x9000, 0x1000))
                if count > 1:
                    self.assertEqual(apps["beta"], 0x80000)

    def test_standard_primary_entries(self):
        rows = self.resolve(
            "bootloader,bootloader,primary,N/A,N/A,\n"
            "partition_table,partition_table,primary,N/A,N/A,\n"
            "bootdata,data,0x42,,4K,\nmain,app,factory,,256K,\n"
        )
        self.assertEqual(rows["bootloader"], ("bootloader", 0, 0x8000))
        self.assertEqual(rows["partition_table"], ("partition_table", 0x8000, 0x1000))
        self.assertEqual(rows["bootdata"][1], 0x9000)
        self.assertEqual(len([row for row in rows.values() if row[0] == "app"]), 1)

    def test_refused_geometries(self):
        for row in ("other,app,factory,0x30001,64K,", "other,app,factory,0x20000,64K,",
                    "other,app,factory,0x400000,64K,", "main,app,test,0x30000,64K,"):
            with self.subTest(row=row), self.assertRaises(subprocess.CalledProcessError):
                self.resolve("main,app,factory,0x20000,64K,\n" + row)

    def test_record(self):
        self.assertEqual(bootdata_record("factory").hex(), "49424431666163746f7279000000000000000000858b6c19")
        with self.assertRaises(ValueError):
            bootdata_record("x" * 17)


if __name__ == "__main__":
    unittest.main()
