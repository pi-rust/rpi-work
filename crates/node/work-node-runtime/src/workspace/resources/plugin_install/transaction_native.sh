#!/bin/sh
# Unix-only offline fixture. The test copies this file to a fresh node directory.
set -eu
base=${0%/*}
case "$1" in
    --help) echo '--resource-capabilities'; exit 0;;
    --resource-capabilities)
        ops='"list","install","remove","update","reinstall"'
        if [ -e "$base/revoked" ]; then ops='"list"'; fi
        printf '{"version":1,"type":"resource_capabilities","loadedFacts":false,"management":{"version":1,"operations":[%s],"commands":{"package":"package","skill":"skill","extension":"extension"},"scopes":["project","global"],"kinds":["package","skill","extension"],"explicitScopeRequired":true,"localSnapshotsOnly":true,"build":false,"network":false}}\n' "$ops"
        exit 0;;
    package|skill|extension) ;;
    *) exit 2;;
esac
if [ "$2" = list ]; then
    printf '{"version":1,"success":true,"operation":"list","scope":"global","kind":"%s","name":null,"data":{"resources":[' "$1"
    separator=''
    for file in "$base/$1-"*.facts; do
        [ -e "$file" ] || continue
        printf '%s' "$separator"
        cat "$file"
        separator=,
    done
    printf ']}}\n'
    exit 0
fi
case "$3" in alpha|beta|last) ;; *) exit 2;; esac
printf '%s %s\n' "$2" "$3" >> "$base/log"
mode=$(cat "$base/mode")
file="$base/$1-$3.facts"
if [ "$2" = remove ]; then
    if [ "$mode" = denied ]; then exit 1; fi
    rm "$file"
    outcome=removed
    resource=null
else
    if [ "$3" = last ] && [ "$mode" != success ]; then
        case "$mode" in
            hold) count=0
                while [ ! -f "$base/release" ] && [ "$count" -lt 500 ]; do sleep 0.02; count=$((count+1)); done;;
            revoked) touch "$base/revoked";;
            drift) sed 's/"version":"1.0.0"/"version":"9.0.0"/' "$base/package-alpha.facts" > "$base/drift"; mv "$base/drift" "$base/package-alpha.facts";;
            corrupt) printf 'invalid' > "$base/node/rpc/projects/other/sessions.json";;
        esac
        if [ "$mode" != lost ] && [ "$mode" != readback ]; then
            printf '{"version":1,"success":false,"error":"fixture refusal","data":{"outcome":"rejected"}}\n'
            exit 1
        fi
    fi
    outcome=installed
    if [ "$2" != install ]; then outcome=replaced; fi
    digest=aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
    resource=$(printf '{"name":"%s","kind":"%s","scope":"global","ownership":"resource","installed":true,"version":"%s","source":"%s","path":"%s/global/%s","recordedDigest":"%s","observed":{"sha256":"%s"}}' "$3" "$1" "$9" "$7" "$base" "$3" "$digest" "$digest")
    printf '%s' "$resource" > "$file"
    if [ "$mode" = lost ] && [ "$3" = last ]; then exit 0; fi
    if [ "$mode" = readback ] && [ "$3" = last ]; then rm "$file"; fi
    if [ "$mode" = legacy ]; then resource=null; fi
    if [ "$mode" = forged ]; then resource=$(printf '%s' "$resource" | sed 's/"ownership":"resource"/"ownership":"legacy-native"/'); fi
fi
printf '{"version":1,"success":true,"operation":"%s","scope":"global","kind":"%s","name":"%s","data":{"outcome":"%s","resource":%s}}\n' "$2" "$1" "$3" "$outcome" "$resource"
