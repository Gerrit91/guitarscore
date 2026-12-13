#!/usr/bin/env bash
# Makes a folder of GuitarScore's Guitar Pro 5 exports to check in Guitar Pro 5 and 7.
#
#   tools/gp5-export-set.sh <output folder> <file or folder>...
#
# For every Guitar Pro file given (folders: every .gp, .gpx, .gp3, .gp4, .gp5 in them), it
# writes <output>/<name>-<format>.gp5 (song.gp -> song-gp.gp5) with `gscore-cli convert --to gp5 --allow-losses`, and what
# GP5 cannot keep (the save's own list of losses) to <output>/losses/<name>.txt. A file the
# export refuses gets <output>/losses/<name>.REFUSED.txt instead. It copies
# guitar-pro-check.ps1 and writes README.txt with the steps for the Guitar Pro side:
#
# 1. guitar-pro-check.ps1 opens each export in a fresh Guitar Pro 5 (the program the
#    files are for), then in a fresh Guitar Pro 7, and notes crashed / hung / dialog /
#    opened / plays (results.csv, screenshots), one output folder per program.
# 2. Each export is saved as .gp in Guitar Pro 7 into guitar-pro-saved/ (by hand).
# 3. GSCORE_GP5_EXPORT_DIR=<output> cargo test -p gscore-io --test test_gp5_exports --
#    --ignored --nocapture lists everything Guitar Pro 7 reads otherwise than we do.
#
# Other people's songs stay out of the repository: point the output at a folder outside
# it (a synced folder shared with the Windows PC).
set -euo pipefail

if [[ $# -lt 2 ]]; then
    sed -n '2,20p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
fi
out=$1
shift
repo=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$out/losses" "$out/guitar-pro-saved"

files=()
for input in "$@"; do
    if [[ -d $input ]]; then
        while IFS= read -r -d '' file; do
            files+=("$file")
        done < <(find "$input" -maxdepth 1 -type f \
            \( -iname '*.gp' -o -iname '*.gpx' -o -iname '*.gp3' -o -iname '*.gp4' -o -iname '*.gp5' \) \
            -print0 | sort -z)
    else
        files+=("$input")
    fi
done

cargo build -q --manifest-path "$repo/Cargo.toml" -p gscore-cli
cli=$(cargo metadata -q --format-version 1 --manifest-path "$repo/Cargo.toml" --no-deps |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')/debug/gscore-cli

exported=0
refused=0
for file in "${files[@]}"; do
    base=$(basename "$file")
    # The source format in the name: a folder may hold one song in several formats.
    name="${base%.*}-${base##*.}"
    # Two inputs of the same name from different folders: the folder's name in front.
    if [[ -e "$out/$name.gp5" ]]; then
        name="$(basename "$(dirname "$file")")-$name"
    fi
    if "$cli" convert "$file" --to gp5 --allow-losses -o "$out/$name.gp5" \
        >"$out/losses/$name.txt" 2>&1; then
        exported=$((exported + 1))
        [[ -s "$out/losses/$name.txt" ]] || echo "nothing lost" >"$out/losses/$name.txt"
    else
        mv "$out/losses/$name.txt" "$out/losses/$name.REFUSED.txt"
        refused=$((refused + 1))
    fi
    rm -f "$out/$name.gp5.bak"
done

cp "$repo/tools/guitar-pro-check.ps1" "$out/"
cat >"$out/README.txt" <<'README'
GuitarScore: Guitar Pro 5 exports to check in Guitar Pro 5 and Guitar Pro 7

*.gp5              GuitarScore's Guitar Pro 5 export of each song.
losses\            what each export could not keep (GP5 has no place for it), as
                   GuitarScore reported it. Guitar Pro should show everything else.
guitar-pro-saved\  empty: for Guitar Pro 7's own save of each export.

1. Do Guitar Pro 5 and Guitar Pro 7 open and play them? (automatic, 30-60 s a file)
   In both, switch the metronome and the count-in off. Keep the PC unlocked and quiet.
   Open PowerShell in this folder and run, first for Guitar Pro 5 (the program these
   files are for; Windows opens .gp5 files with it, and it starts slowly):
     powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder . -Out guitar-pro-check-gp5 -WaitSeconds 40
   then for Guitar Pro 7 (the path to your GuitarPro7.exe):
     powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder . -Out guitar-pro-check-gp7 -GuitarPro "C:\Program Files\Arobas Music\Guitar Pro 7\GuitarPro7.exe"
   Results: results.csv and screenshots\ in each of the two folders.
   Look at the screenshots too: "opened" says nothing about empty bars or wrong notes.

2. Guitar Pro's reading (by hand):
   Open each .gp5 in Guitar Pro 7 and save it as .gp into guitar-pro-saved\ under the
   same name (Song.gp5 -> guitar-pro-saved\Song.gp). Anything Guitar Pro says while
   opening is worth a line in notes.txt.

3. On the Linux side, GuitarScore compares Guitar Pro's saves with its own reading of
   the exports and lists every difference.
README

echo "$exported exported, $refused refused, into $out"
