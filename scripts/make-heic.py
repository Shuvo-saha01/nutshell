#!/usr/bin/env python3
"""Make a HEIC still image from an image, using FFmpeg's x265 encoder.

Few systems have a HEIC encoder (libheif's needs the x265 plugin), but FFmpeg
with libx265 is common. FFmpeg can't write HEIF, so this script encodes one
frame into an MP4 and moves the HEVC data and its decoder configuration
(hvcC) into a minimal HEIF container (ISO/IEC 23008-12): one coded image item
with its size (ispe) and configuration (hvcC) properties.

    scripts/make-heic.py input.png output.heic
"""
import os
import struct
import subprocess
import sys
import tempfile


def boxes(data, start=0, end=None):
    """Yield (type, payload_start, box_end) for the boxes in data[start:end]."""
    end = len(data) if end is None else end
    pos = start
    while pos + 8 <= end:
        size, kind = struct.unpack(">I4s", data[pos:pos + 8])
        header = 8
        if size == 1:
            size = struct.unpack(">Q", data[pos + 8:pos + 16])[0]
            header = 16
        elif size == 0:
            size = end - pos
        yield kind.decode("latin-1"), pos + header, pos + size
        pos += size


def find(data, path, start=0, end=None):
    """Payload range of the first box at a path such as moov/trak/mdia."""
    first, _, rest = path.partition("/")
    for kind, p, e in boxes(data, start, end):
        if kind == first:
            return (p, e) if not rest else find(data, rest, p, e)
    raise SystemExit(f"box {path} not found")


def box(kind, payload):
    return struct.pack(">I4s", 8 + len(payload), kind.encode()) + payload


def full(kind, version, flags, payload):
    return box(kind, struct.pack(">I", (version << 24) | flags) + payload)


def main(src, dst):
    with tempfile.TemporaryDirectory() as tmp:
        mp4 = os.path.join(tmp, "frame.mp4")
        subprocess.run(
            ["ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-i", src, "-frames:v", "1",
             "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
             "-c:v", "libx265", "-x265-params", "log-level=error:keyint=1", "-tag:v", "hvc1", mp4],
            check=True)
        data = open(mp4, "rb").read()

    stbl = find(data, "moov/trak/mdia/minf/stbl")
    stsd = find(data, "stsd", *stbl)
    # stsd: version/flags, entry count, then the hvc1 sample entry; its child
    # boxes start after 8 + 70 bytes of VisualSampleEntry fields.
    entry_start = stsd[0] + 8
    entry = next(boxes(data, entry_start, stsd[1]))
    width, height = struct.unpack(">HH", data[entry[1] + 24:entry[1] + 28])
    hvcc_payload = find(data, "hvcC", entry[1] + 78, entry[2])
    hvcc = box("hvcC", data[hvcc_payload[0]:hvcc_payload[1]])
    stsz = find(data, "stsz", *stbl)
    sample_size = struct.unpack(">I", data[stsz[0] + 4:stsz[0] + 8])[0] or \
        struct.unpack(">I", data[stsz[0] + 12:stsz[0] + 16])[0]
    stco = find(data, "stco", *stbl)
    offset = struct.unpack(">I", data[stco[0] + 8:stco[0] + 12])[0]
    sample = data[offset:offset + sample_size]

    ftyp = box("ftyp", b"heic" + struct.pack(">I", 0) + b"mif1heic")

    def meta(extent_offset):
        hdlr = full("hdlr", 0, 0, struct.pack(">I", 0) + b"pict" + bytes(12) + b"\0")
        pitm = full("pitm", 0, 0, struct.pack(">H", 1))
        iloc = full("iloc", 0, 0, bytes([0x44, 0x00]) + struct.pack(">HHHHII", 1, 1, 0, 1, extent_offset, len(sample)))
        infe = full("infe", 2, 0, struct.pack(">HH", 1, 0) + b"hvc1" + b"\0")
        iinf = full("iinf", 0, 0, struct.pack(">H", 1) + infe)
        ispe = full("ispe", 0, 0, struct.pack(">II", width, height))
        ipco = box("ipco", hvcc + ispe)
        ipma = full("ipma", 0, 0, struct.pack(">IHB", 1, 1, 2) + bytes([0x81, 0x02]))
        return full("meta", 0, 0, hdlr + pitm + iloc + iinf + box("iprp", ipco + ipma))

    head = len(ftyp) + len(meta(0)) + 8  # + mdat header
    with open(dst, "wb") as f:
        f.write(ftyp + meta(head) + box("mdat", sample))


if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    main(sys.argv[1], sys.argv[2])
