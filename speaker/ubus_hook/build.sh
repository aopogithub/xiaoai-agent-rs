#!/usr/bin/env bash
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
out=${OUT:-"$here/libxiaodu_ubus_hook.so"}
cc=${CC:-arm-linux-gnueabihf-gcc}
libc_dir=${DEVICE_LIBC_DIR:-}

if ! command -v "$cc" >/dev/null 2>&1; then
    echo "ARM hard-float compiler not found: $cc" >&2
    exit 1
fi

cc_path=$(command -v "$cc")
toolchain_host_lib=$(cd "$(dirname "$cc_path")/../lib/x86_64-linux-gnu" 2>/dev/null && pwd || true)
if compgen -G "$toolchain_host_lib/libbfd-*-armhf.*.so" >/dev/null 2>&1; then
    export LD_LIBRARY_PATH="$toolchain_host_lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi

if [[ -z "$libc_dir" ]]; then
    echo "Set DEVICE_LIBC_DIR to a directory containing the speaker's libc.so.6 and libdl.so.2" >&2
    exit 1
fi

for lib in libc.so.6 libdl.so.2; do
    if [[ ! -f "$libc_dir/$lib" ]]; then
        echo "Missing $libc_dir/$lib" >&2
        exit 1
    fi
done

"$cc" -shared -fPIC -nostdlib -fno-stack-protector -O2 \
    -Wall -Wextra -Wno-unused-parameter \
    -o "$out" "$here/xiaodu_ubus_hook.c" \
    "$libc_dir/libdl.so.2" "$libc_dir/libc.so.6" \
    -Wl,--no-undefined -Wl,-soname,libxiaodu_ubus_hook.so

echo "Built $out"
