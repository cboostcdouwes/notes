"""Builds the package from the interface as the server has it.

The messages and the stub are generated from the interface's proto file, and the interface's
version is copied beside them; neither is kept in the repository. The package is therefore built
from a checkout that has `crates/ethercat-grpc/proto` beside this folder.
"""

import shutil
import tempfile
from pathlib import Path

from setuptools import setup
from setuptools.command.build_py import build_py

HERE = Path(__file__).resolve().parent
PACKAGE = "ethercat_machine"
INTERFACE = HERE.parent / "crates" / "ethercat-grpc" / "proto"
VERSION = INTERFACE / "INTERFACE_VERSION"


def generate(package: Path) -> None:
    """Writes the generated modules and the interface's version into the package's folder."""
    import grpc_tools
    from grpc_tools import protoc

    package.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as staging:
        # The stub imports the messages by the proto file's path, so the file is compiled from
        # a folder named as the package.
        staged = Path(staging) / PACKAGE
        staged.mkdir()
        shutil.copy(INTERFACE / "machine.proto", staged)
        failed = protoc.main([
            "protoc",
            f"--proto_path={staging}",
            f"--proto_path={Path(grpc_tools.__file__).parent / '_proto'}",
            f"--python_out={package.parent}",
            f"--pyi_out={package.parent}",
            f"--grpc_python_out={package.parent}",
            f"{PACKAGE}/machine.proto",
        ])
    if failed:
        raise SystemExit(f"protoc could not compile {INTERFACE / 'machine.proto'}")
    shutil.copy(VERSION, package / VERSION.name)


class build_with_the_interface(build_py):
    def run(self):
        super().run()
        # An editable install runs from this folder, so the generated files go here.
        generate(HERE / "src" / PACKAGE if self.editable_mode else Path(self.build_lib) / PACKAGE)


setup(version=VERSION.read_text().strip(), cmdclass={"build_py": build_with_the_interface})
