#!/usr/bin/env bash
# Generate sample files for every supported input format into tests/fixtures.
# Hand-written sources live in tests/fixtures/src; everything else is derived
# with independent tools (LibreOffice, ImageMagick, FFmpeg) so the tests don't
# validate Nutshell's output with Nutshell's own encoders.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
F="$ROOT/tests/fixtures"
SRC="$F/src"
cd "$F"

need() { command -v "$1" >/dev/null || { echo "missing tool: $1" >&2; exit 1; }; }
need soffice; need ffmpeg; need convert

PROFILE="$(mktemp -d)"
trap 'rm -rf "$PROFILE"' EXIT
lo() { soffice -env:UserInstallation="file://$PROFILE" --headless --norestore --convert-to "$1" --outdir "$F" "${@:2}" >/dev/null 2>&1; }

cp "$SRC"/sample.{html,md,txt,csv,svg} .

# Documents
lo "docx:MS Word 2007 XML" --infilter="HTML (StarWriter)" sample.html
lo "doc:MS Word 97" --infilter="HTML (StarWriter)" sample.html
lo "odt:writer8" --infilter="HTML (StarWriter)" sample.html
lo "rtf:Rich Text Format" --infilter="HTML (StarWriter)" sample.html
lo "pdf:writer_pdf_Export" --infilter="HTML (StarWriter)" sample.html

# Spreadsheets
lo "xlsx:Calc MS Excel 2007 XML" --infilter="CSV:44,34,76,1" sample.csv
lo "xls:MS Excel 97" --infilter="CSV:44,34,76,1" sample.csv
lo "ods:calc8" --infilter="CSV:44,34,76,1" sample.csv

# Presentations
lo "odp:impress8" "$SRC/sample.fodp"
lo "pptx:Impress MS PowerPoint 2007 XML" "$SRC/sample.fodp"
lo "ppt:MS PowerPoint 97" "$SRC/sample.fodp"

# Images (ImageMagick)
convert -size 320x200 gradient:'#0ea5e9-#1e293b' -fill '#f59e0b' -draw 'circle 160,100 160,150' \
  \( -size 320x200 xc:none -fill white -draw 'rectangle 0,0 80,200' \) -compose over -composite sample.png
convert sample.png -background white -flatten -quality 90 sample.jpg
convert sample.png -quality 85 sample.webp
convert sample.png BMP3:sample.bmp
convert sample.png -compress lzw sample.tiff
convert sample.png -resize 64x64 sample.ico
convert sample.png -quality 60 sample.avif
# HEIC: few systems can encode it; wrap an x265 frame from FFmpeg
"$ROOT/scripts/make-heic.py" sample.png sample.heic

# Media (FFmpeg test sources, 2 seconds)
FF="ffmpeg -hide_banner -loglevel error -y"
$FF -f lavfi -i testsrc2=size=320x240:rate=25 -f lavfi -i sine=frequency=440:sample_rate=44100 -t 2 -c:v libx264 -pix_fmt yuv420p -c:a aac sample.mp4
$FF -i sample.mp4 -c:v libvpx-vp9 -b:v 300k -c:a libopus sample.webm
$FF -i sample.mp4 -c copy sample.mkv
# Animated GIF (2 s) — exercises both GIF → video and first-frame image export
$FF -i sample.mp4 -vf 'fps=10,scale=160:-1' sample.gif
$FF -i sample.mp4 -c copy sample.mov
$FF -i sample.mp4 -c:v mpeg4 -c:a libmp3lame sample.avi
$FF -f lavfi -i sine=frequency=440:sample_rate=44100 -t 2 sample.wav
$FF -i sample.wav -c:a libmp3lame sample.mp3
$FF -i sample.wav -c:a flac sample.flac
$FF -i sample.wav -c:a libvorbis sample.ogg
$FF -i sample.wav -c:a libopus sample.opus
$FF -i sample.wav -c:a aac sample.m4a

# Corrupt and hostile inputs
mkdir -p corrupt
head -c 2048 /dev/urandom > corrupt/random.pdf
printf '%%PDF-1.7\n1 0 obj\n<< /Type /Catalog' > corrupt/truncated.pdf
head -c 1500 sample.docx > corrupt/truncated.docx
head -c 300 sample.png > corrupt/truncated.png
: > corrupt/empty.xlsx
printf 'not really a spreadsheet' > corrupt/text-as.xlsx
head -c 4096 sample.mp4 > corrupt/truncated.mp4

ls -1 "$F" | grep -v '^src$\|^corrupt$' | wc -l | xargs echo "fixtures:"
