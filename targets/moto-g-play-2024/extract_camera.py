"""Generate the camera's register tables and colour tuning from the RETUS vendor partition.

    python3 targets/moto-g-play-2024/extract_camera.py [--vendor DIR] [--check]

Reads four files of the factory `vendor_a` partition (lib64/camera), as
extract_speaker.py unpacks it into the shared firmware cache
(build/moto-fogona/service-ref/vendor-files), checks their SHA-256 and writes:

- s5kjns_tables.rs, ov08f_tables.rs: the image sensors' register tables, for
  the Camera service (camera.rs). The rear sensor's is stock mode 0, the largest
  one Motorola's software defines: 4080 x 3072 at 30 frames per second.
- apps/lib/violet/src/photo/tuning.rs: black level, white-balance reference
  points, colour matrices, lens shading and tone curves, for the software that
  turns raw frames into pictures (apps/lib/violet/src/photo).

--check compares instead of writing. The files are Qualcomm "Chromatix"
parameter binaries: a table of named symbols, then their data; a symbol's data
names others as (count, symbol number) pairs.
"""
import argparse
import hashlib
import struct
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
FILES = {
    "com.qti.sensormodule.mot_fogona_s5kjns_qtech.bin": "91772cb7be16ddcf",
    "com.qti.sensormodule.mot_ov08f_tsp.bin": "8b7d08c51e3a0815",
    "com.qti.tuned.mot_fogona_s5kjns.bin": "9bc0886b877b1713",
    "com.qti.tuned.mot_ov08f.bin": "6b3e11954334c21a",
}
DELAY = 0xFFFF  # an address no sensor register has: wait `data` microseconds


class Chromatix:
    """A parameter binary: symbol number -> (name, offset, size) and the data."""

    def __init__(self, path):
        d = self.raw = path.read_bytes()
        if d[:20] != b"QTI Chromatix Header":
            sys.exit(f"{path} is not a Chromatix binary")
        at, count = struct.unpack_from("<II", d, 0x98)
        parts = [struct.unpack_from("<QQQ", d, at + 24 * i) for i in range(count)]
        (_, table, size), (_, self.base, _) = parts[:2]
        self.symbols, self.order = {}, []
        for p in range(table, table + size - 0x47, 0x48):
            number = struct.unpack_from("<Q", d, p)[0]
            name = d[p + 8:p + 40].split(b"\0")[0].decode("latin1")
            offset, length = struct.unpack_from("<QQ", d, p + 0x38)
            self.symbols[number] = (name, offset, length)
            self.order.append(number)

    def data(self, number):
        _, offset, length = self.symbols[number]
        return self.raw[self.base + offset:self.base + offset + length]

    def named(self, name):
        return [n for n in self.order if self.symbols[n][0] == name and self.symbols[n][2]]


def words(data, kind="Q"):
    return struct.unpack(f"<{len(data) // struct.calcsize(kind)}{kind}", data)


# ---------- register tables ----------
def registers(b, number):
    """[(address, value, bytes, delay)] of one regSetting."""
    out = []
    data = b.data(number)
    for at in range(0, len(data), 80):
        _, _, address, count, value, _, kind, _, delayed, delay = words(data[at:at + 80])
        if count != 1 or kind not in (1, 2):
            sys.exit(f"register {address:#x}: unexpected form")
        out.append((address, words(b.data(value), "I")[0], kind, words(b.data(delay), "I")[0] if delayed else 0))
    return out


def resolutions(b):
    """Per mode: width, height, line length, frame length, frames per second, register table."""
    data = b.data(b.named("resolutionData")[0])
    tables = b.named("regSetting")
    streams = [n for n in b.order if b.symbols[n][0] == "streamConfiguration"]
    out, size = [], len(data) // len(streams)
    for i, stream in enumerate(streams):
        mode = data[i * size:(i + 1) * size]
        w = words(mode)
        vc, dt, _, _, width, height, bits, _ = words(b.data(stream)[:64])
        if (vc, dt, bits) != (0, 0x2B, 10) or w[2] != stream or w[19] not in tables:
            sys.exit(f"mode {i}: unexpected stream")
        out.append(dict(width=width, height=height, line=w[3], frame=w[4], fps=struct.unpack_from("<d", mode, 80)[0],
                        table=registers(b, w[19])))
    return out


def driver(b, slot):
    """One of the module's own lists: the number in word `slot` of sensorDriverData."""
    return registers(b, words(b.data(b.named("sensorDriverData")[0]))[slot])


STREAM_ON, STREAM_OFF = 67, 69


def pairs(table, wide):
    out = []
    for address, value, kind, delay in table:
        if kind != (2 if wide else 1):
            sys.exit(f"register {address:#x} is {kind} bytes wide")
        out.append((address, value))
        if delay:
            out.append((DELAY if wide else 0xFF, delay if wide else delay // 1000))
    return out


def rust_pairs(name, table, digits):
    body, line = [], "   "
    for address, value in table:
        item = f" [{address:#0{digits + 2}x}, {value:#0{digits + 2}x}],"
        if len(line) + len(item) > 118:
            body.append(line)
            line = "   "
        line += item
    return "\n".join([f"pub static {name}: [[u{digits * 4}; 2]; {len(table)}] = [", *body, line, "];"])


def rear_tables(b):
    mode = resolutions(b)[0]
    text = [
        "// Generated by extract_camera.py from the RETUS factory image; do not edit.",
        f"//! The rear S5KJNS (mot_fogona_s5kjns_qtech), stock mode 0: {mode['width']} x {mode['height']} RAW10, four lanes,",
        f"//! {mode['fps']:.2f} frames per second. [address, value], 16 bits each; address {DELAY:#x} waits that many",
        "//! microseconds. The module's other variant (qtech_2nd) has the same tables.",
        "",
        f"pub const WIDTH: usize = {mode['width']};",
        f"pub const HEIGHT: usize = {mode['height']};",
        "/// Lines in a frame, and pixel clocks in a line, as the table sets them.",
        f"pub const FRAME_LINES: u32 = {mode['frame']};",
        f"pub const LINE_CLOCKS: u32 = {mode['line']};",
        "/// Frames per second x 100.",
        f"pub const FPS_100: u32 = {round(mode['fps'] * 100)};",
        rust_pairs("INIT", pairs(init_list(b), True), 4),
        rust_pairs("FULL", pairs(mode["table"], True), 4),
    ]
    return "\n".join(text) + "\n"


def init_list(b):
    """initSettings names the sensor's one start-up list."""
    count, number = words(b.data(b.named("initSettings")[0]))[-2:]
    del count
    return registers(b, number)


def front_tables(b):
    mode = resolutions(b)[0]
    text = [
        "// Generated by extract_camera.py from the RETUS factory image; do not edit.",
        f"//! The front OV08F10 (mot_ov08f_tsp), stock mode 0: {mode['width']} x {mode['height']} RAW10, two lanes,",
        f"//! {mode['fps']:.2f} frames per second. [address, value], 8 bits each; address 0xff waits that many",
        "//! milliseconds (the sensor has no register 0xff).",
        "",
        f"pub const WIDTH: usize = {mode['width']};",
        f"pub const HEIGHT: usize = {mode['height']};",
        f"pub const FRAME_LINES: u32 = {mode['frame']};",
        "/// Frames per second x 100.",
        f"pub const FPS_100: u32 = {round(mode['fps'] * 100)};",
        rust_pairs("INIT", pairs(init_list(b), False), 2),
        rust_pairs("FULL", pairs(mode["table"], False), 2),
        rust_pairs("STREAM_ON", pairs(driver(b, STREAM_ON), False), 2),
        rust_pairs("STREAM_OFF", pairs(driver(b, STREAM_OFF), False), 2),
    ]
    return "\n".join(text) + "\n"


# ---------- colour tuning ----------
def aec_regions(b, number):
    """[(lux index from, to, count, child)]: 48 bytes each: two pairs of floats, a count, a child."""
    out, data = [], b.data(number)
    for at in range(0, len(data), 48):
        lo, _, hi, _ = struct.unpack_from("<fIfI", data, at)
        count, child = struct.unpack_from("<QQ", data, at + 32)
        out.append((lo, hi, count, child))
    return out


def cct_regions(b, number, count, floats):
    data = b.data(number)
    size = len(data) // count
    out = []
    for i in range(count):
        lo, _, hi, _ = struct.unpack_from("<fIfI", data, i * size)
        out.append((lo, hi, struct.unpack_from(f"<{floats}f", data, i * size + 16)))
    return out


# A channel's 17 x 13 gains, and one word that brings the next channel to 8 bytes.
MESH_WORDS = 17 * 13 + 1


def tuning(b, module, sensor, lsc_region):
    out = {"sensor": sensor}
    # The module's noise model: variance per signal = first x ISO + second (ISO 100 is gain 1).
    noise = words(module.data(module.named("noiseCoefficent")[0]), "d")
    out["shot"] = (noise[1], noise[0] * 100)
    lens = [v for v in words(module.data(module.named("moduleConfiguration")[0]), "d") if 1e-3 < abs(v) < 1e5]
    crop = struct.unpack_from("<d", module.data(module.named("sensorDriverData")[0]), 784)[0]
    out["optics"] = (lens[0], lens[1], round(lens[0] * crop))
    points = words(b.data(b.named("refPtV1")[0]), "f")
    # Ten (red/green, blue/green) points of a grey card, bluest light first.
    pts = [p for p in points[12:] if p]
    out["grey"] = list(zip(pts[::2], pts[1::2]))
    out["ccm"] = []
    for lo, hi, count, child in aec_regions(b, b.named("mod_cc13_aec_data")[0]):
        out["ccm"].append((lo, hi, cct_regions(b, child, count, 9)))
    lsc = aec_regions(b, b.named("mod_lsc35_aec_data")[0])[lsc_region]
    out["lsc"] = []
    for lo, hi, values in cct_regions(b, lsc[3], lsc[2], 4 * MESH_WORDS):
        channels = [values[c * MESH_WORDS:][:17 * 13] for c in range(4)]
        if not all(1.0 <= v < 8.0 for channel in channels for v in channel):
            sys.exit("lens shading: unexpected form")
        out["lsc"].append((lo, hi, channels))
    out["gamma"] = gamma(b)
    return out


def gamma(b):
    """The first tone curve set's curves by lux index: [(from, to, 257 values 0..255)]."""
    out = []
    for lo, hi, count, child in aec_regions(b, b.named("mod_gamma15_aec_data")[0]):
        # One curve per light temperature, all channels alike: the middle one.
        data = b.data(child)
        size = len(data) // count
        channel = struct.unpack_from("<Q", data, (count // 2) * size + size - 8)[0]
        body = b.data(channel)
        if b.symbols[channel][0] != "mod_gamma15_channel_data":
            sys.exit("gamma: unexpected form")
        out.append((lo, hi, struct.unpack_from("<257f", body, 8)))
    return out


def rust_tuning(sets):
    text = [
        "// Generated by targets/moto-g-play-2024/extract_camera.py from the RETUS factory image; do not edit.",
        "//! The Moto G Play 2024's stock colour tuning, for the two image sensors.",
        "use super::color::{Matrix, Mesh, Optics, Tone, Tuning};",
        "",
        "pub static ALL: [&Tuning; %d] = [%s];" % (len(sets), ", ".join("&" + s["name"] for s in sets)),
    ]
    for s in sets:
        n = s["name"]
        text.append(f"\npub static {n}: Tuning = Tuning {{")
        text.append(f"    sensor: {s['sensor']:#06x},")
        text.append("    shot: (%.3e, %.3e)," % s["shot"])
        text.append("    optics: Optics { focal_mm: %.2f, f_number: %.1f, focal_35: %d }," % s["optics"])
        text.append("    grey: &[" + ", ".join(f"({r:.4f}, {g:.4f})" for r, g in s["grey"]) + "],")
        text.append("    matrices: &[")
        for lo, hi, ccts in s["ccm"]:
            for clo, chi, m in ccts:
                text.append(f"        Matrix {{ lux: ({lo:.0f}.0, {hi:.0f}.0), kelvin: ({clo:.0f}.0, {chi:.0f}.0), m: ["
                            + ", ".join(f"{v:.4f}" for v in m) + "] },")
        text.append("    ],")
        text.append("    tones: &[")
        for lo, hi, curve in s["gamma"]:
            text.append(f"        Tone {{ lux: ({lo:.0f}.0, {hi:.0f}.0), curve: [")
            for i in range(0, 257, 24):
                text.append("            " + ", ".join(f"{v:.0f}" for v in curve[i:i + 24]) + ",")
            text.append("        ] },")
        text.append("    ],")
        text.append("    meshes: &[")
        for clo, chi, mesh in s["lsc"]:
            text.append("        // Gains x 1024 on 17 x 13 points: red, green (red rows), green (blue rows), blue.")
            text.append(f"        Mesh {{ kelvin: ({clo:.0f}.0, {chi:.0f}.0), gains: [")
            for channel in range(4):
                text.append("            [")
                for row in range(13):
                    values = mesh[channel][row * 17:][:17]
                    text.append("                " + ", ".join(f"{round(v * 1024)}" for v in values) + ",")
                text.append("            ],")
            text.append("        ] },")
        text.append("    ],")
        text.append("};")
    return "\n".join(text) + "\n"


def default_vendor():
    common = subprocess.run(["git", "rev-parse", "--path-format=absolute", "--git-common-dir"], cwd=HERE,
                            check=True, capture_output=True, text=True).stdout.strip()
    return Path(common).parent / "build/moto-fogona/service-ref/vendor-files"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--vendor", type=Path, default=None, help="the unpacked vendor partition")
    parser.add_argument("--check", action="store_true", help="compare with the files in the repository")
    args = parser.parse_args()
    folder = (args.vendor or default_vendor()) / "lib64/camera"
    bins = {}
    for name, digest in FILES.items():
        path = folder / name
        if not path.is_file():
            sys.exit(f"{path} is missing: run extract_speaker.py on the factory ZIP first")
        if hashlib.sha256(path.read_bytes()).hexdigest()[:16] != digest:
            sys.exit(f"{path} is not the file of build U1TFS34.100-35-14-1-21")
        bins[name] = Chromatix(path)
    rear, front, rear_tuned, front_tuned = bins.values()
    outputs = {
        HERE / "s5kjns_tables.rs": rear_tables(rear),
        HERE / "ov08f_tables.rs": front_tables(front),
        REPO / "apps/lib/violet/src/photo/tuning.rs": rust_tuning([
            {"name": "S5KJNS", **tuning(rear_tuned, rear, 0x38EE, 1)},
            {"name": "OV08F10", **tuning(front_tuned, front, 0x0846, 0)},
        ]),
    }
    stale = False
    for path, text in outputs.items():
        if args.check:
            if not path.is_file() or path.read_text() != text:
                print(f"{path.relative_to(REPO)} differs from the factory image")
                stale = True
        else:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text)
            print(f"{path.relative_to(REPO)}: {len(text)} bytes")
    sys.exit(1 if stale else 0)


if __name__ == "__main__":
    main()
