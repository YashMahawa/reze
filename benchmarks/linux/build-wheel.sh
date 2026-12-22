#!/bin/sh
# Builds linux/wheel (needs wayland-scanner and the wayland-client headers).
set -e
cd "$(dirname "$0")"
wayland-scanner client-header wlr-virtual-pointer-unstable-v1.xml wlr-virtual-pointer-unstable-v1-client-protocol.h
wayland-scanner private-code wlr-virtual-pointer-unstable-v1.xml wlr-virtual-pointer.c
cc -O2 -I. wheel.c wlr-virtual-pointer.c $(pkg-config --cflags --libs wayland-client) -o wheel
rm wlr-virtual-pointer.c wlr-virtual-pointer-unstable-v1-client-protocol.h
