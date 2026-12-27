#!/bin/bash
if [[ "$2" == --crate-name && "$3" == gpui ]]; then
  export RUSTC_BOOTSTRAP=gpui
  set -- "$@" '-Zcrate-attr=feature(drop_guard)'
elif [[ "$2" == --crate-name && "$3" == gpui_platform_linux ]]; then
  export RUSTC_BOOTSTRAP=gpui_platform_linux
  set -- "$@" '-Zcrate-attr=feature(trim_prefix_suffix)'
fi
exec "$@"
