"""Build hooks of the kappy package (pyproject.toml; Phase 14 of
docs/rust-rewrite/PLAN.md).

Metadata hook: the package version (see version()).

Build hook:
- writes kappy/_version.py into the wheel and the sdist (it is never
  written into the source tree);
- when KAPPY_BIN_DIR is set, puts the Rust agents of that directory into
  the wheel as kappy/bin/ and makes the wheel a platform wheel
  py3-none-PLAT. KappaStd starts kappy/bin/KappaSwitchman, which starts
  KaMoHa, KaSimAgent and KaSaAgent from its own directory. Windows has
  no KappaSwitchman (rust/README.md, "Platforms"): its wheel carries the
  three other agents only.

Environment:
  KAPPY_BIN_DIR     directory with the built agents (cargo's target/dist)
  KAPPY_TARGET      Rust target triple of those binaries (default: the host)
  KAPPY_WHEEL_PLAT  wheel platform tag, overrides the one derived from the
                    target (e.g. manylinux_2_17_x86_64)
  KAPPY_VERSION     package version, as is
  KAPPA_VERSION     release tag (v4.1.3 -> 4.1.3), if KAPPY_VERSION is unset

dev/kappy/build-wheel.sh sets these.
"""

import os
import platform
import re
import subprocess
import sys
import tempfile

from hatchling.builders.hooks.plugin.interface import BuildHookInterface
from hatchling.metadata.plugin.interface import MetadataHookInterface

ROOT = os.path.dirname(os.path.abspath(__file__))
AGENTS = ["KaMoHa", "KaSimAgent", "KaSaAgent"]
SWITCHMAN = "KappaSwitchman"


def _fallback_version():
    with open(os.path.join(ROOT, "pyproject.toml"), encoding="utf-8") as f:
        m = re.search(r'^fallback-version\s*=\s*"([^"]+)"', f.read(), re.M)
    return m.group(1) if m else "0"


def _git(*args):
    try:
        out = subprocess.run(["git", "-C", ROOT] + list(args),
                             stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                             check=True)
    except (OSError, subprocess.CalledProcessError):
        return None
    return out.stdout.decode("utf-8", "replace").strip()


def _normalize(v, origin):
    from packaging.version import InvalidVersion, Version
    try:
        return str(Version(v))
    except InvalidVersion:
        raise ValueError("kappy: %s gives %r, which is not a PEP 440 version"
                         % (origin, v))


def version():
    """The package version, from (first match wins):
    1. KAPPY_VERSION;
    2. KAPPA_VERSION with a leading v removed (the release workflow sets it
       to the tag; the binaries print it with --version);
    3. git describe --tags --match 'v[0-9]*' of this checkout:
       v4.1.3 -> 4.1.3, v4.1.3-5-gabc1234 -> 4.1.3.post5+gabc1234
       (+ .dirty with uncommitted changes);
    4. kappy/_version.py, when building from an sdist;
    5. fallback-version of pyproject.toml + g<commit> (a checkout without a
       v* tag), or the fallback alone without git."""
    v = os.environ.get("KAPPY_VERSION")
    if v:
        return _normalize(v, "KAPPY_VERSION")
    v = os.environ.get("KAPPA_VERSION")
    if v:
        return _normalize(v[1:] if v[:1] in "vV" else v, "KAPPA_VERSION")
    top = _git("rev-parse", "--show-toplevel")
    if top and os.path.realpath(top) == os.path.realpath(ROOT):
        d = _git("describe", "--tags", "--match", "v[0-9]*", "--dirty", "--long")
        if d:
            m = re.match(r"^v(.+)-(\d+)-g([0-9a-f]+)(-dirty)?$", d)
            if m:
                base, n, sha, dirty = m.groups()
                local = [] if n == "0" else ["g" + sha]
                if dirty:
                    local.append("dirty")
                v = base + ("" if n == "0" else ".post" + n)
                return _normalize(v + ("+" + ".".join(local) if local else ""),
                                  "git describe " + d)
        sha = _git("rev-parse", "--short", "HEAD")
        dirty = _git("status", "--porcelain", "--untracked-files=no")
        local = ["g" + sha] if sha else []
        if dirty:
            local.append("dirty")
        return _normalize(_fallback_version()
                          + ("+" + ".".join(local) if local else ""),
                          "fallback-version")
    vf = os.path.join(ROOT, "kappy", "_version.py")
    if os.path.isfile(vf):
        with open(vf, encoding="utf-8") as f:
            m = re.search(r'^__version__\s*=\s*"([^"]+)"', f.read(), re.M)
        if m:
            return m.group(1)
    return _normalize(_fallback_version(), "fallback-version")


def _host_target():
    m = platform.machine().lower()
    arch = {"amd64": "x86_64", "x64": "x86_64", "arm64": "aarch64"}.get(m, m)
    if sys.platform.startswith("linux"):
        return arch + "-unknown-linux-gnu"
    if sys.platform == "darwin":
        return arch + "-apple-darwin"
    if sys.platform == "win32":
        return arch + "-pc-windows-msvc"
    raise ValueError("kappy: unknown host platform %s %s; set KAPPY_TARGET"
                     % (sys.platform, m))


def platform_tag(target):
    """Wheel platform tag of the Rust target triple. macOS: the deployment
    targets of rustc's defaults (11.0 on arm64, 10.12 on x86_64). Linux:
    linux_ARCH, which dev/kappy/build-wheel.sh turns into a manylinux tag
    with auditwheel."""
    arch = target.split("-")[0]
    if "-linux-" in target:
        return "linux_" + arch
    if target.endswith("-apple-darwin"):
        return {"aarch64": "macosx_11_0_arm64",
                "x86_64": "macosx_10_12_x86_64"}[arch]
    if "-windows-" in target:
        return {"x86_64": "win_amd64", "aarch64": "win_arm64",
                "i686": "win32"}[arch]
    raise ValueError("kappy: no wheel platform tag for target %s; "
                     "set KAPPY_WHEEL_PLAT" % target)


class KappyMetadataHook(MetadataHookInterface):
    def update(self, metadata):
        metadata["version"] = version()


class KappyBuildHook(BuildHookInterface):
    def initialize(self, version_, build_data):
        force = build_data.setdefault("force_include", {})
        if not os.path.isfile(os.path.join(ROOT, "kappy", "_version.py")):
            self._tmp = tempfile.TemporaryDirectory(prefix="kappy-build-")
            vf = os.path.join(self._tmp.name, "_version.py")
            with open(vf, "w", encoding="utf-8") as f:
                f.write('"""Written by hatch_build.py."""\n'
                        '__version__ = "%s"\n' % self.metadata.version)
            force[vf] = "kappy/_version.py"
        if self.target_name != "wheel":
            return
        bin_dir = os.environ.get("KAPPY_BIN_DIR")
        if not bin_dir:
            return  # pure wheel: py3-none-any, no binaries
        target = os.environ.get("KAPPY_TARGET") or _host_target()
        windows = "-windows-" in target
        exe = ".exe" if windows else ""
        names = AGENTS if windows else [SWITCHMAN] + AGENTS
        missing = [n + exe for n in names
                   if not os.path.isfile(os.path.join(bin_dir, n + exe))]
        if missing:
            raise FileNotFoundError("kappy: KAPPY_BIN_DIR=%s lacks %s"
                                    % (bin_dir, ", ".join(missing)))
        for n in names:
            force[os.path.join(bin_dir, n + exe)] = "kappy/bin/" + n + exe
        plat = os.environ.get("KAPPY_WHEEL_PLAT") or platform_tag(target)
        build_data["pure_python"] = False
        build_data["tag"] = "py3-none-" + plat

    def finalize(self, version_, build_data, artifact_path):
        tmp = getattr(self, "_tmp", None)
        if tmp is not None:
            tmp.cleanup()
