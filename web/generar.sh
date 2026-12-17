#!/bin/sh
# genera index.html (página pública de descarga) a partir de plantilla.html
cd "$(dirname "$0")"
ver=$(sed -n 's/^version = "\(.*\)"/\1/p' ../app/Cargo.toml)
url="https://akbiyzfywnhzpsbsyqpd.supabase.co/storage/v1/object/public/descargas"
repo="${CS2COACH_REPO:-https://github.com/Ivan-73-14/cs2-coach}"   # se fija al crear el repositorio público
icon=$(base64 -w0 ../app/assets/icon.png)
python3 -c "
import sys
s=open('plantilla.html').read().replace('__URL__',sys.argv[1]).replace('__VER__',sys.argv[2]).replace('__ICON__',sys.argv[3]).replace('__REPO__',sys.argv[4])
open('index.html','w').write(s)" "$url" "$ver" "$icon" "$repo"
