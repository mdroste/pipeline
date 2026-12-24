#!/bin/sh
# Checks the app's library on eight cores. `turn.py` gives this to Cargo as its
# compiler for `cargo check` and `cargo clippy`, which make nothing that runs.
#
# The compiler still calls this experimental, so it has to be unlocked. That is
# done for the app's library alone, because some dependencies change what they
# build when they see it unlocked. Set PIPELINE_SERIAL_CHECKS=1 to go without.
case " $* " in
*" --crate-name pipeline_gui_lib "*) RUSTC_BOOTSTRAP=1 exec "$@" -Zthreads=8 ;;
esac
exec "$@"
