#!/usr/bin/env bash
# Run an experimental runtime image through the Proton command supplied by Steam.
set -euo pipefail

fail() {
    printf 'Cuprum Proton probe: %s\n' "$*" >&2
    exit 1
}

(( $# >= 2 )) || fail 'expected a runtime directory followed by Steam %command%'
runtime=$(cd -- "$1" && pwd -P) || fail 'could not open the runtime directory'
shift
exe=$runtime/game/CasualtiesUnknown.exe
[[ -f "$runtime/generation.json" && -f "$exe" ]] || fail 'expected a published Cuprum runtime image'

command=("$@")
index=-1
for ((i = 0; i + 2 < ${#command[@]}; i++)); do
    if [[ ${command[i]##*/} == proton &&
          ${command[i+1]} == waitforexitandrun &&
          ${command[i+2]##*/} == CasualtiesUnknown.exe ]]; then
        (( index == -1 )) || fail 'found multiple Proton game arguments'
        index=$((i + 2))
    fi
done
(( index >= 0 )) || fail 'could not find CasualtiesUnknown.exe in the Proton command'

command[index]=$exe
cd -- "$runtime/game"
exec "${command[@]}"
