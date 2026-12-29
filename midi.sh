#!/bin/bash

cargo run --release -p zhudipm-dsp --example render_midi -- "$1" out_expressive.wav --sr 44100 "${@:2}"
