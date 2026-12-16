"""Collect a relocatable GTK and audio runtime on the Linux release builder."""
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
LAUNCHER = HERE / "launch.sh"
TOOLS = ("pactl", "timeout", "tar", "gzip")
# GStreamer loads capture, analysis and codec plugins on demand. WebRTC is linked in Rust.
PLUGINS = """
    coreelements app audioconvert audioresample audiotestsrc volume equalizer
    spectrum opus adpcmenc flac pulseaudio pipewire
""".split()
PIPEWIRE = "rt protocol-native client-node client-device adapter metadata session-manager".split()
SPA = ("audioconvert/libspa-audioconvert", "support/libspa-support", "support/libspa-dbus")
# Keep the system dynamic loader and its matching glibc together.
GLIBC = {
    "libc.so.6", "libm.so.6", "libmvec.so.1", "libdl.so.2", "libpthread.so.0",
    "libresolv.so.2", "librt.so.1", "libutil.so.1", "libanl.so.1", "ld-linux-x86-64.so.2",
}


def links(file, library_path=None):
    # Only inspect the local build and distribution-provided ELF objects.
    env = {"LC_ALL": "C"}
    if library_path:
        env["LD_LIBRARY_PATH"] = str(library_path)
    result = subprocess.check_output(
        ["/lib64/ld-linux-x86-64.so.2", "--list", file], text=True, env=env)
    for line in result.splitlines():
        if " => " in line:
            name, path = line.strip().split(" => ", 1)
            if name not in GLIBC and not name.startswith("/"):
                yield name, Path(path.rsplit(" (0x", 1)[0])


def digest_list(folder):
    files = sorted((p for p in folder.rglob("*") if p.is_file()), key=lambda p: p.as_posix())
    return "".join(f"{hashlib.sha256(p.read_bytes()).hexdigest()}  runtime/{p.relative_to(folder)}\n"
                   for p in files)


def library_name(name):
    # The desktop's Fontconfig understands the host's font rules. Keep a
    # matched fallback library and rules for desktops without Fontconfig.
    return f"fonts/{name}" if name == "libfontconfig.so.1" else name


def verify_links(folder):
    lib = folder / "lib"
    for pattern in ("bin/*", "libexec/*", "lib/**/*.so"):
        for file in folder.glob(pattern):
            for name, path in links(file, f"{lib}:{lib}/fonts"):
                if path.resolve() != (lib / library_name(name)).resolve():
                    raise ValueError(f"{file.name} needs an unbundled library: {path}")


def native_notices(sources, dest):
    """Include distribution copyright texts and versions alongside crate notices."""
    files = set()
    if shutil.which("dpkg-query"):
        # Debian's merged /usr still records some paths under /lib or /bin.
        paths = [str(p) for p in sorted(sources)]
        result = subprocess.run(["dpkg-query", "-S", *paths], text=True, capture_output=True)
        owners = {}
        for line in result.stdout.splitlines():
            if ": /" in line:
                owner, path = line.rsplit(": ", 1)
                owners[path] = owner.split(":")[0]
        for path in set(paths) - owners.keys():
            old = path.removeprefix("/usr")
            owner = subprocess.check_output(["dpkg-query", "-S", old], text=True)
            owners[path] = owner.split(":")[0]
        packages = sorted(set(owners.values()))
        inventory = subprocess.check_output(
            ["dpkg-query", "-W", "-f=${binary:Package} ${Version}\n", *packages])
        files.update(Path("/usr/share/doc") / pkg / "copyright" for pkg in packages)
        files.update(Path("/usr/share/common-licenses").glob("*"))
    elif shutil.which("pacman"):
        packages = sorted(set(subprocess.check_output(
            ["pacman", "-Qoq", *sorted(sources)], text=True).splitlines()))
        inventory = subprocess.check_output(["pacman", "-Q", *packages])
        info = subprocess.check_output(["pacman", "-Qi", *packages], text=True,
                                       env={**os.environ, "LC_ALL": "C"})
        licenses = Path("/usr/share/licenses")
        for line in info.splitlines():
            if line.startswith("Name "):
                name = line.split(":", 1)[1].strip()
            if line.startswith("Licenses "):
                for license_id in line.split(":", 1)[1].split():
                    path = licenses / "spdx" / f"{license_id}.txt"
                    if path.is_file():
                        files.add(path)
                inventory += (name + " " + line.split(":", 1)[1].strip() + "\n").encode()
        for pkg in packages:
            files.update(p for p in (licenses / pkg).rglob("*") if p.is_file())
    else:
        raise RuntimeError("Build on Debian/Ubuntu or Arch to collect native package notices.")
    with dest.open("wb") as out:
        out.write(b"Bundled Linux runtime packages\n\n" + inventory)
        for path in sorted(files):
            out.write(f"\n\n--- {path} ---\n".encode())
            out.write(path.read_bytes())


def fallback_icons(folder, sources):
    # GTK searches the desktop's own theme before hicolor. A monochrome
    # symbolic PNG uses the alpha channel as the foreground colour mask.
    icons = Path("/usr/share/icons/Adwaita")
    with tempfile.TemporaryDirectory() as tmp:
        css = Path(tmp) / "symbolic.css"
        css.write_text("path { fill: black !important; }")
        for name in ("emblem-system", "network-wireless", "folder-open", "edit-delete",
                     "view-refresh", "window-minimize", "window-close",
                     "media-playback-stop", "object-select", "phone", "go-next"):
            source = next(icons.glob(f"*/*/{name}-symbolic.svg"), None)
            if source is None:
                raise ValueError(f"Missing Adwaita icon: {name}")
            sources.add(source.resolve())
            for size in (16, 32):
                dest = folder / f"share/icons/hicolor/{size}x{size}/actions"
                dest.mkdir(parents=True, exist_ok=True)
                subprocess.run(["rsvg-convert", "-s", css, "-w", str(size), "-o",
                                dest / f"{name}-symbolic.symbolic.png", source], check=True)


def populate(folder, binary):
    # A rolling distribution may require a newer glibc and CPU than the
    # release baseline. Optionally collect from a prepared Linux root instead.
    root = os.getenv("ANYSPEAKER_RUNTIME_ROOT")
    if root:
        folder.mkdir(parents=True)
        subprocess.run([
            "bwrap", "--unshare-all", "--die-with-parent", "--clearenv",
            "--setenv", "PATH", "/usr/bin:/bin", "--setenv", "LC_ALL", "C.UTF-8",
            "--ro-bind", Path(root).resolve(strict=True), "/", "--proc", "/proc", "--dev", "/dev",
            "--tmpfs", "/tmp", "--ro-bind", __file__, "/tmp/runtime.py",
            "--ro-bind", HERE / "fonts.conf", "/tmp/fonts.conf",
            "--ro-bind", binary, "/tmp/anyspeaker", "--bind", folder, "/tmp/runtime",
            "--chdir", "/tmp", "python3", "-B", "-c",
            "import runtime; from pathlib import Path; runtime.populate(Path('/tmp/runtime'), Path('/tmp/anyspeaker'))",
        ], check=True)
        verify_links(folder)
        return
    libdir = Path(subprocess.check_output(
        ["pkg-config", "--variable=libdir", "gstreamer-1.0"], text=True).strip())
    share = Path("/usr/share")
    objects = [binary]
    sources = set()

    def include(source, name, elf=False):
        source = source.resolve(strict=True)
        if not source.is_relative_to("/usr") or not source.is_file():
            raise ValueError(f"Expected a distribution file: {source}")
        sources.add(source)
        dest = folder / name
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)
        dest.chmod(0o755 if name.startswith("bin/") else 0o644)
        if elf:
            objects.append(source)

    (folder / "libexec").mkdir(parents=True)
    shutil.copy2(binary, folder / "libexec/anyspeaker")
    for tool in TOOLS:
        include(Path("/usr/bin") / tool, f"bin/{tool}", True)
    modules = [f"gstreamer-1.0/libgst{name}.so" for name in PLUGINS]
    modules += [f"pipewire-0.3/libpipewire-module-{name}.so" for name in PIPEWIRE]
    modules += [f"spa-0.2/{name}.so" for name in SPA]
    modules += ["gio/modules/libgiognutls.so", "gio/modules/libdconfsettings.so"]
    for module in modules:
        include(libdir / module, f"lib/{module}", True)

    # GTK's own Adwaita theme uses SVGs for checkmarks. On classic
    # GdkPixbuf builds, register the loader by soname so the cache can move.
    pixbuf = libdir / "gdk-pixbuf-2.0"
    svg = pixbuf / "2.10.0/loaders/libpixbufloader-svg.so"
    if svg.is_file():
        include(svg, f"lib/{svg.name}", True)
        cache = subprocess.check_output([pixbuf / "gdk-pixbuf-query-loaders", svg], text=True)
        (folder / "lib/pixbuf-loaders.cache").write_text(cache.replace(str(svg), svg.name))
    elif "libglycin-2.so.0" not in dict(links(binary)):
        raise ValueError("Install the GdkPixbuf SVG loader (librsvg2-common).")
    include(share / "pipewire/client.conf", "share/pipewire/client.conf")
    # Supply defaults on minimal desktops while leaving the user's GTK theme,
    # fonts, icon search order and desktop settings intact.
    include(share / "icons/hicolor/index.theme", "share/icons/hicolor/index.theme")
    fallback_icons(folder, sources)
    # Match the rule syntax to our libfontconfig even on newer desktops.
    for rule in ("40-nonlatin", "45-generic", "45-latin", "49-sansserif",
                 "50-user", "60-generic", "60-latin", "65-nonlatin"):
        include(share / f"fontconfig/conf.avail/{rule}.conf", f"share/fonts/conf.d/{rule}.conf")
    shutil.copyfile(HERE / "fonts.conf", folder / "share/fonts/fonts.conf")
    schemas = "glib-2.0/schemas"
    for name in ("org.gnome.desktop.enums.xml", "org.gnome.desktop.interface.gschema.xml",
                 "org.gnome.desktop.wm.preferences.gschema.xml", "org.gnome.system.proxy.gschema.xml",
                 "org.gtk.Settings.FileChooser.gschema.xml", "org.gtk.Settings.ColorChooser.gschema.xml"):
        include(share / schemas / name, f"share/{schemas}/{name}")
    subprocess.run(["glib-compile-schemas", "--strict", folder / "share" / schemas], check=True)
    query = subprocess.check_output(
        ["pkg-config", "--variable=gio_querymodules", "gio-2.0"], text=True).strip()
    subprocess.run([query or "gio-querymodules", folder / "lib/gio/modules"], check=True)

    libraries = {}
    for obj in objects:
        for name, path in links(obj):
            path = path.resolve(strict=True)
            if not re.fullmatch(r"[A-Za-z0-9_.+-]+", name) or libraries.setdefault(name, path) != path:
                raise ValueError(f"Conflicting library resolution for {name}")
    for name, path in libraries.items():
        include(path, f"lib/{library_name(name)}")
    native_notices(sources, folder / "share/native-notices.txt")
    verify_links(folder)
